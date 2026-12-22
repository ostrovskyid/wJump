#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod action;
mod app;
mod hints;
mod keyboard;
mod model;
mod overlay;
mod scanner;
mod strategy;

use std::time::Instant;
use windows::core::Result;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};

const USAGE: &str = "wJump - click anything with the keyboard

  wjump [--log FILE]       run in the background; Ctrl+; shows hints
  wjump --quit             stop the running instance
  wjump --scan HWND [N]    time N scans of a window and print a summary
  wjump --dump HWND        list hint, name and position of every element found";

fn main() -> Result<()> {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let running = unsafe { FindWindowW(overlay::CLASS, None) };
    match args[..] {
        [] | ["--log", _] if running.is_ok() => {
            eprintln!("wJump is already running");
            Ok(())
        }
        [] => app::run(None),
        ["--log", path] => app::run(Some(path)),
        ["--quit"] => match running {
            Ok(hwnd) => unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) },
            Err(_) => Ok(()),
        },
        ["--scan", hwnd, ref rest @ ..] => {
            let hwnd: isize = hwnd.parse().expect("HWND must be a decimal number");
            let n = rest.first().map_or(5, |n| n.parse().expect("N must be a number"));
            bench(HWND(hwnd as _), n)
        }
        ["--dump", hwnd] => {
            let hwnd: isize = hwnd.parse().expect("HWND must be a decimal number");
            dump(HWND(hwnd as _))
        }
        _ => {
            println!("{USAGE}");
            Ok(())
        }
    }
}

/// Prints counts and timings only, never element names: those can be private.
fn bench(hwnd: HWND, runs: usize) -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let mut scanner = scanner::Scanner::new()?;
    for run in 1..=runs {
        let start = Instant::now();
        let found = scanner.scan(hwnd)?;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        let named = found.iter().filter(|e| !e.name.is_empty()).count();
        let invokable = found.iter().filter(|e| e.invokable).count();
        println!("run={run} ms={ms:.1} elements={} named={named} invokable={invokable}", found.len());
    }
    Ok(())
}

fn dump(hwnd: HWND) -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let found = scanner::Scanner::new()?.scan(hwnd)?;
    for (label, e) in hints::labels(found.len()).iter().zip(&found) {
        println!("{label}\t{}\t{}\t{:?}", e.name, e.kind, e.rect);
    }
    Ok(())
}
