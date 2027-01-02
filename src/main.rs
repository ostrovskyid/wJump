#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod action;
mod adjust;
mod alt_tab;
mod app;
mod apps;
mod arrange;
mod board;
mod canvas;
mod clipboard;
mod codes;
mod commands;
mod config;
mod desktop;
mod dock;
mod dock_menu;
mod controls;
mod copied;
mod copied_host;
mod controls_host;
mod dock_window;
mod extension;
mod extension_host;
mod files;
mod find_files;
mod google;
mod grid;
mod help;
mod habits;
mod hints;
mod history;
mod icons;
mod input;
mod keyboard;
mod launcher;
mod links;
mod load;
mod load_host;
mod timer;
mod today;
mod today_host;
mod layer;
mod layer_hook;
mod layouts;
mod letters;
mod menus;
mod model;
mod night_light;
mod mouse;
mod now;
mod now_host;
mod ocr;
mod opened;
mod overlay;
mod picture;
mod places;
mod pointer;
mod record;
mod record_hook;
mod repeat;
mod report;
mod retype;
mod scanner;
mod scenes;
mod scroll;
mod search;
mod select;
mod sequence;
mod session;
mod signs;
mod signs_host;
mod settings;
mod skin;
mod strategy;
mod sums;
mod switcher;
mod tabs;
mod taskbar;
mod training;
mod tray;
mod tray_icons;
mod tutor;
mod usage;
mod virtual_desktop;
mod webview;
mod win_tap;
mod worker;

use std::path::PathBuf;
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

  wjump                    run in the background
  wjump --settings         open the settings window
  wjump --tutor            learn and practise the keys
  wjump --quit             stop the running instance

  --config FILE            use this settings file instead of the usual one
  --log FILE               write timings and errors, never names of items

  wjump --scan HWND [N]    time N scans of a window and print a summary
  wjump --dump HWND        list hint, name, type and position of every element found
  wjump --inputs HWND      time a search for text fields and list their positions
  wjump --links HWND       list the addresses of links, with timing
  wjump --menus HWND       list the entries of closed classic menus
  wjump --tabs HWND        list the tabs of a browser window, with timing
  wjump --controls         list what the control panel shows, with timing
  wjump --apps             list the apps for the launcher, with timing
  wjump --ocr HWND         list the text read from a window";

fn main() -> Result<()> {
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
    }
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let config = take_option(&mut args, "--config").map_or_else(files::default_config, PathBuf::from);
    let log = take_option(&mut args, "--log");
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let running = unsafe { FindWindowW(overlay::CLASS, None) };
    match args[..] {
        // Starting it again is the natural way to look for its settings.
        [] if running.is_ok() => settings::run(config),
        [] => app::run(config, log.as_deref()),
        [taskbar::GUARD, process, note] => {
            taskbar::guard(process.parse().unwrap_or(0), note.as_ref());
            Ok(())
        }
        ["--settings"] => settings::run(config),
        ["--tutor"] => tutor::run(config),
        ["--quit"] => match running {
            Ok(hwnd) => unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) },
            Err(_) => Ok(()),
        },
        ["--scan", hwnd, ref rest @ ..] => {
            let n = rest.first().map_or(5, |n| n.parse().expect("N must be a number"));
            bench(window(hwnd), n)
        }
        ["--dump", hwnd] => {
            init_com()?;
            // The letters it has now, or would get. They are not written back.
            let letters = files::load(&config).0.letters;
            let found = scanner::Scanner::new()?.scan(window(hwnd))?;
            let app = desktop::app_name(window(hwnd));
            let labels = files::load_letters(&config).assign(&app, model::Find::Clickable, &found, &letters);
            for (label, e) in labels.iter().zip(&found) {
                println!("{label}\t{}\t{}\t{:?}", e.name, e.kind, e.rect);
            }
            Ok(())
        }
        ["--inputs", hwnd] => {
            init_com()?;
            let scanner = scanner::Scanner::new()?;
            let start = Instant::now();
            let found = scanner.text_fields(window(hwnd))?;
            println!("ms={:.1} fields={}", start.elapsed().as_secs_f64() * 1000.0, found.len());
            found.iter().for_each(|e| println!("{}\t{:?}", e.kind, e.rect));
            Ok(())
        }
        ["--links", hwnd] => {
            init_com()?;
            let scanner = scanner::Scanner::new()?;
            let start = Instant::now();
            let found = scanner.links(window(hwnd))?;
            println!("ms={:.1} links={}", start.elapsed().as_secs_f64() * 1000.0, found.len());
            found.iter().for_each(|e| println!("{}\t{:?}", e.name, e.rect));
            Ok(())
        }
        ["--menus", hwnd] => {
            menus::read(window(hwnd)).iter().for_each(|m| println!("{:?}\t{}", m.run, m.path));
            Ok(())
        }
        ["--tabs", hwnd] => {
            init_com()?;
            let start = Instant::now();
            let found = tabs::Reader::new()?.tabs(window(hwnd))?;
            println!("ms={:.1} tabs={}", start.elapsed().as_secs_f64() * 1000.0, found.len());
            found.iter().for_each(|(name, _)| println!("{name}"));
            Ok(())
        }
        ["--files", text] => {
            find_files::print(text);
            Ok(())
        }
        ["--controls"] => {
            let start = Instant::now();
            let host = controls_host::Host::new(0);
            println!("{}", controls_host::battery());
            while start.elapsed().as_secs() < 2 {
                host.found().iter().for_each(|c| println!("ms={:.0}\t{:?}\t{}\t{:?}", start.elapsed().as_secs_f64() * 1000.0, c.what, c.name, c.value));
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            Ok(())
        }
        ["--apps"] => {
            init_com()?;
            let start = Instant::now();
            let all = apps::now();
            println!("ms={:.1} apps={}", start.elapsed().as_secs_f64() * 1000.0, all.len());
            let start = Instant::now();
            let windows: Vec<_> = desktop::windows(HWND::default()).into_iter().map(|w| w.hwnd).collect();
            let open = apps::of_windows(&all, &windows);
            println!("ms={:.1} windows={} open={}", start.elapsed().as_secs_f64() * 1000.0, windows.len(), open.len());
            all.iter().for_each(|(i, a)| println!("{}\t{}\t{}", if open.iter().any(|o| o.0 == *i) { "open" } else { "" }, a.name, a.program.is_some()));
            Ok(())
        }
        ["--ocr", hwnd] => {
            init_com()?;
            let start = Instant::now();
            for e in ocr::read(scanner::window_rect(window(hwnd))?, false)? {
                println!("{}\t{:?}", e.name, e.rect);
            }
            eprintln!("{:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
            Ok(())
        }
        _ => {
            println!("{USAGE}");
            Ok(())
        }
    }
}

fn take_option(args: &mut Vec<String>, name: &str) -> Option<String> {
    let at = args.iter().position(|a| a == name)?;
    args.remove(at);
    (at < args.len()).then(|| args.remove(at))
}

fn window(number: &str) -> HWND {
    HWND(number.parse::<isize>().expect("HWND must be a decimal number") as _)
}

fn init_com() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok() }
}

/// Prints counts and timings only, never element names: those can be private.
fn bench(hwnd: HWND, runs: usize) -> Result<()> {
    init_com()?;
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
