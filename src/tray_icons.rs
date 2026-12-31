//! Icons that apps have next to the clock: which one a name means, and the program behind it. Windows only tells the
//! names of icons; the programs are in a list that it keeps for its own settings.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use windows::core::{w, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DEFAULT};

const KEY: &str = r"Control Panel\NotifyIconSettings";

/// The icon that is meant. Its name can go on with what is new, as in "Mail - 3 unread".
pub fn find<S: AsRef<str>>(names: &[S], wanted: &str) -> Option<usize> {
    let wanted = wanted.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let names: Vec<String> = names.iter().map(|n| n.as_ref().trim().to_lowercase()).collect();
    // Not "Mailbox" for "Mail".
    let is_word = |rest: &str| !rest.starts_with(char::is_alphanumeric);
    let begins = |n: &String| n.strip_prefix(&wanted).is_some_and(is_word);
    let has = |n: &String| n.match_indices(&wanted).any(|(at, _)| !n[..at].ends_with(char::is_alphanumeric) && is_word(&n[at + wanted.len()..]));
    names.iter().position(|n| *n == wanted).or_else(|| names.iter().position(begins)).or_else(|| names.iter().position(has))
}

/// The part of a name that stays the same.
fn short(name: &str) -> &str {
    let line = name.lines().next().unwrap_or_default();
    let end = [" - ", " – ", " — ", ": ", " | ", " (", ","].iter().filter_map(|s| line.find(s)).min().unwrap_or(line.len());
    line[..end].trim()
}

/// The program that an icon with this name belongs to. Looked for once, as nothing tells when that changes.
pub fn program(name: &str) -> Option<String> {
    static KNOWN: LazyLock<Mutex<HashMap<String, Option<String>>>> = LazyLock::new(Default::default);
    let mut known = KNOWN.lock().unwrap();
    known.entry(name.to_string()).or_insert_with(|| {
        let mut all = entries();
        all.retain(|(_, program)| Path::new(program).exists());
        let texts: Vec<&str> = all.iter().map(|(text, _)| short(text)).collect();
        let programs: Vec<&str> = all.iter().map(|(_, program)| stem(program)).collect();
        find(&texts, name).or_else(|| find(&programs, name)).map(|i| all[i].1.clone())
    }).clone()
}

/// Names of icons to choose from: those of programs that are running.
pub fn names() -> Vec<String> {
    let running = running();
    let is_running = |program: &str| Path::new(program).file_name().is_some_and(|f| running.contains(&f.to_string_lossy().to_lowercase()));
    let mut names: Vec<String> = vec![];
    for (text, program) in entries().into_iter().filter(|e| is_running(&e.1)) {
        let name = Some(short(&text)).filter(|t| !t.is_empty()).unwrap_or(stem(&program));
        if !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            names.push(name.into());
        }
    }
    names.sort_by_key(|n| n.to_lowercase());
    names
}

fn stem(program: &str) -> &str {
    Path::new(program).file_stem().and_then(|s| s.to_str()).unwrap_or_default()
}

/// The first text and the program of every icon that Windows has seen.
fn entries() -> Vec<(String, String)> {
    let mut all = vec![];
    unsafe {
        let mut list = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(KEY), None, KEY_READ, &mut list).is_err() {
            return all;
        }
        for index in 0.. {
            let mut name = [0u16; 64];
            let mut size = name.len() as u32;
            if RegEnumKeyExW(list, index, Some(PWSTR(name.as_mut_ptr())), &mut size, None, None, None, None).is_err() {
                break;
            }
            let entry = PCWSTR(name.as_ptr());
            if let Some(program) = text(list, entry, w!("ExecutablePath")).and_then(|p| full_path(&p)) {
                all.push((text(list, entry, w!("InitialTooltip")).unwrap_or_default(), program));
            }
        }
        let _ = RegCloseKey(list);
    }
    all
}

unsafe fn text(list: HKEY, entry: PCWSTR, value: PCWSTR) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    RegGetValueW(list, entry, value, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
    Some(String::from_utf16_lossy(&text[..text.iter().position(|&c| c == 0)?]))
}

/// Paths can begin with the id of a folder, as in "{6D809377-...}\App\app.exe".
fn full_path(path: &str) -> Option<String> {
    let Some((id, rest)) = path.strip_prefix('{').and_then(|p| p.split_once('}')) else { return Some(path.into()) };
    let id = GUID::from_u128(u128::from_str_radix(&id.replace('-', ""), 16).ok()?);
    unsafe {
        let folder = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None).ok()?;
        let path = folder.to_string().ok().map(|f| f + rest);
        CoTaskMemFree(Some(folder.0 as _));
        path
    }
}

fn running() -> HashSet<String> {
    let mut found = HashSet::new();
    unsafe {
        let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return found };
        let mut one = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut next = Process32FirstW(all, &mut one);
        while next.is_ok() {
            let end = one.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            found.insert(String::from_utf16_lossy(&one.szExeFile[..end]).to_lowercase());
            next = Process32NextW(all, &mut one);
        }
        let _ = CloseHandle(all);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_finds_its_icon() {
        let names = ["Mailbox", "New in Mail", "Mail - 3 unread", "", "Cloud\nUp to date"];
        assert_eq!(find(&names, "mail"), Some(2), "the start is better than the middle");
        assert_eq!(find(&names, "Mailbox"), Some(0));
        assert_eq!(find(&names[..2], "Mail"), Some(1));
        assert_eq!(find(&names, "Cloud"), Some(4));
        assert_eq!((find(&names, "Box"), find(&names, " ")), (None, None));
        assert_eq!(find(&["Пошта: 3"], "пошта"), Some(0));
    }

    #[test]
    fn only_the_part_that_stays_is_offered() {
        assert_eq!(["Mail - 3 unread", "Cloud\nUp to date", "Sync: done", "Plain", "A, B", ""].map(short), ["Mail", "Cloud", "Sync", "Plain", "A", ""]);
        assert_eq!(full_path(r"C:\App\app.exe").as_deref(), Some(r"C:\App\app.exe"));
        assert_eq!(full_path("{nothing}\\app.exe"), None);
    }
}
