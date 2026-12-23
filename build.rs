//! Puts the icon and version details into the exe. Writes the compiled resource file (.res) itself,
//! which saves a dependency; the linker does the rest.
//! Format: https://learn.microsoft.com/windows/win32/menurc/resource-file-formats

use std::env::var;
use std::path::Path;

const ICON: u16 = 3;
const GROUP_ICON: u16 = 14;
const VERSION: u16 = 16;

fn main() {
    println!("cargo:rerun-if-changed=assets/wjump.ico");
    println!("cargo:rerun-if-changed=build.rs");
    let ico = std::fs::read("assets/wjump.ico").expect("assets/wjump.ico");

    let mut res = Vec::new();
    add(&mut res, 0, 0, &[]); // an empty entry marks the file as 32-bit resources
    // An .ico file is a list of 16-byte entries plus images. In an exe the images are resources of
    // their own, and the last field of each entry is the image's number instead of its position.
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut group = ico[..6].to_vec();
    for i in 0..count {
        let entry = &ico[6 + 16 * i as usize..][..16];
        let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
        let (size, offset) = (number(8), number(12));
        add(&mut res, ICON, i + 1, &ico[offset..offset + size]);
        group.extend(&entry[..12]);
        group.extend((i + 1).to_le_bytes());
    }
    add(&mut res, GROUP_ICON, 1, &group);
    add(&mut res, VERSION, 1, &version_info());

    let file = Path::new(&var("OUT_DIR").unwrap()).join("wjump.res");
    std::fs::write(&file, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", file.display());
}

fn pad(data: &mut Vec<u8>) {
    data.resize(data.len().next_multiple_of(4), 0);
}

fn add(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    const HEADER: u32 = 32;
    const US_ENGLISH: u16 = 0x409;
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(HEADER.to_le_bytes());
    for v in [0xFFFF, kind, 0xFFFF, id, 0, 0, 0, if kind == 0 { 0 } else { US_ENGLISH }] {
        res.extend(v.to_le_bytes()); // type, name, data version, memory flags, language
    }
    res.extend([0; 8]); // version, characteristics
    res.extend(data);
    pad(res);
}

/// One node of the version tree: sizes, name, value, children.
fn node(name: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let units = if text { value.len() / 2 } else { value.len() };
    let mut out = vec![0, 0];
    out.extend((units as u16).to_le_bytes());
    out.extend((text as u16).to_le_bytes());
    out.extend(wide(name));
    pad(&mut out);
    out.extend(value);
    for child in children {
        pad(&mut out);
        out.extend(child);
    }
    let size = out.len() as u16;
    out[..2].copy_from_slice(&size.to_le_bytes());
    out
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn version_info() -> Vec<u8> {
    let part = |name: &str| var(format!("CARGO_PKG_VERSION_{name}")).unwrap().parse::<u32>().unwrap();
    let (high, low) = (part("MAJOR") << 16 | part("MINOR"), part("PATCH") << 16);
    // Signature, structure version, file and product version, flags, Windows, application.
    let fixed = [0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0];
    let fixed: Vec<u8> = fixed.into_iter().flat_map(u32::to_le_bytes).collect();
    let version = var("CARGO_PKG_VERSION").unwrap();
    let texts = [
        ("FileDescription", "wJump"), // what Task Manager shows
        ("ProductName", "wJump"),
        ("FileVersion", &version),
        ("ProductVersion", &version),
        ("OriginalFilename", "wjump.exe"),
        ("LegalCopyright", "MIT License"),
    ];
    let texts: Vec<_> = texts.iter().map(|(k, v)| node(k, true, &wide(v), &[])).collect();
    let table = node("040904B0", true, &[], &texts); // US English, Unicode
    let translation = node("Translation", false, &[0x09, 0x04, 0xB0, 0x04], &[]);
    node(
        "VS_VERSION_INFO",
        false,
        &fixed,
        &[node("StringFileInfo", true, &[], &[table]), node("VarFileInfo", true, &[], &[translation])],
    )
}
