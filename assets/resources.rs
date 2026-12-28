// Included by the build scripts of the three programs: gives each .exe the icon and the name that
// Explorer, Task Manager and the administrator prompt show. The linker takes a .res file as it is, so
// no resource compiler is needed.

const ICON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/samehands.ico");

pub fn link(description: &str, file: &str) {
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    // An empty entry says "32-bit resources"; then the pictures, their list, and the version.
    let mut res = entry(0, 0, &[]);
    let ico = std::fs::read(ICON).expect("the icon");
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut list = ico[..6].to_vec();
    for i in 0..count {
        let e = &ico[6 + 16 * i as usize..][..16];
        let number = |at: usize| u32::from_le_bytes(e[at..at + 4].try_into().unwrap()) as usize;
        res.extend(entry(3, i + 1, &ico[number(12)..][..number(8)]));
        list.extend(&e[..12]);
        list.extend((i + 1).to_le_bytes());
    }
    res.extend(entry(14, 1, &list));
    res.extend(entry(16, 1, &version(description, file)));
    let out = std::path::Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("samehands.res");
    std::fs::write(&out, res).expect("writing the resources");
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

fn pad(v: &mut Vec<u8>) {
    v.resize(v.len().next_multiple_of(4), 0);
}

fn entry(kind: u16, id: u16, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend((data.len() as u32).to_le_bytes());
    v.extend(32u32.to_le_bytes());
    [0xFFFF, kind, 0xFFFF, id].iter().for_each(|n: &u16| v.extend(n.to_le_bytes()));
    v.extend(0u32.to_le_bytes());
    let (flags, language) = if kind == 0 { (0u16, 0u16) } else { (0x1030, 0x0409) };
    v.extend(flags.to_le_bytes());
    v.extend(language.to_le_bytes());
    v.extend([0; 8]);
    v.extend(data);
    pad(&mut v);
    v
}

/// One block of a version resource: its length, the length of its value, 1 for text, the name, the value.
fn block(name: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0, 0];
    let length = if text { value.len() / 2 } else { value.len() };
    v.extend((length as u16).to_le_bytes());
    v.extend(u16::from(text).to_le_bytes());
    v.extend(utf16(name));
    pad(&mut v);
    v.extend(value);
    for c in children {
        pad(&mut v);
        v.extend(c);
    }
    let length = (v.len() as u16).to_le_bytes();
    v[..2].copy_from_slice(&length);
    v
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

fn version(description: &str, file: &str) -> Vec<u8> {
    let number =
        |part: &str| std::env::var(format!("CARGO_PKG_VERSION_{part}")).unwrap().parse::<u32>().unwrap();
    let (high, low) = (number("MAJOR") << 16 | number("MINOR"), number("PATCH") << 16);
    let mut fixed = Vec::new();
    // Signature, structure version, file version, product version, flags, "for Windows NT", "a program".
    [0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0]
        .iter()
        .for_each(|n: &u32| fixed.extend(n.to_le_bytes()));
    let text = |name: &str, value: &str| block(name, true, &utf16(value), &[]);
    let v = std::env::var("CARGO_PKG_VERSION").unwrap();
    let strings = [
        text("CompanyName", "The Same Hands authors"),
        text("FileDescription", description),
        text("FileVersion", &v),
        text("LegalCopyright", "MIT OR Apache-2.0"),
        text("OriginalFilename", file),
        text("ProductName", "Same Hands"),
        text("ProductVersion", &v),
    ];
    // 0409 = English (US), 04B0 = Unicode.
    let table = block("040904B0", true, &[], &strings);
    let translation = block("Translation", false, &[0x09, 0x04, 0xB0, 0x04], &[]);
    let children =
        [block("StringFileInfo", true, &[], &[table]), block("VarFileInfo", true, &[], &[translation])];
    block("VS_VERSION_INFO", false, &fixed, &children)
}
