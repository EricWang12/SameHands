//! The fonts of the system that the window runs on. What a system does not have is left out.

use eframe::egui::{FontData, FontDefinitions, FontFamily};
use std::path::Path;
use std::sync::Arc;

pub fn strong() -> FontFamily {
    FontFamily::Name("strong".into())
}

pub fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}

/// A font, and what it is for: "text", "semibold", "symbols" (⌘ ⌥ ⌃ ⇧), "cjk" (names in Chinese), or
/// pictures.
type Found = Vec<(&'static str, FontData)>;

fn read(file: impl AsRef<Path>) -> Option<FontData> {
    std::fs::read(file).ok().map(FontData::from_owned)
}

/// The fonts of Windows itself.
#[cfg(windows)]
fn system() -> Found {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let dir = Path::new(&windows).join("Fonts");
    let files = [
        ("text", "segoeui.ttf"),
        ("semibold", "seguisb.ttf"),
        ("symbols", "seguisym.ttf"),
        ("cjk", "msyh.ttc"),
        ("fluent", "SegoeIcons.ttf"),
        ("mdl2", "segmdl2.ttf"),
    ];
    files.into_iter().filter_map(|(name, file)| Some((name, read(dir.join(file))?))).collect()
}

/// The font of the desktop, and for the rest what the system picks (fontconfig).
#[cfg(target_os = "linux")]
fn system() -> Found {
    let ask = |program: &str, args: &[&str]| {
        let out = std::process::Command::new(program).args(args).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let find = |pattern: &str| {
        let said = ask("fc-match", &["-f", "%{file}\n%{index}", pattern])?;
        let (file, index) = said.split_once('\n')?;
        let index: u32 = index.parse().ok()?;
        // The upper half is the number of a style within a font for many.
        Some(FontData { index: index & 0xFFFF, ..read(file)? })
    };
    // 'Ubuntu Sans 11'
    let desktop = ask("gsettings", &["get", "org.gnome.desktop.interface", "font-name"]).unwrap_or_default();
    let family = desktop.trim_matches('\'').trim_end_matches(|c: char| c.is_ascii_digit() || c == '.').trim();
    let family = if family.is_empty() { "sans-serif" } else { family };
    let all = [
        ("text", find(family)),
        ("semibold", find(&format!("{family}:semibold")).map(semibold)),
        ("symbols", find(":charset=2318")),
        ("cjk", find("sans-serif:lang=zh-cn")),
    ];
    all.into_iter().filter_map(|(name, font)| Some((name, font?))).collect()
}

/// The fonts of macOS itself.
#[cfg(target_os = "macos")]
fn system() -> Found {
    let dir = Path::new("/System/Library/Fonts");
    let first = |files: &[&str]| files.iter().find_map(|f| read(dir.join(f)));
    let all = [
        ("text", first(&["SFNS.ttf", "Helvetica.ttc"])),
        ("semibold", first(&["SFNS.ttf"]).map(semibold)),
        ("symbols", first(&["Apple Symbols.ttf"])),
        ("cjk", first(&["PingFang.ttc", "Hiragino Sans GB.ttc", "STHeiti Light.ttc"])),
    ];
    all.into_iter().filter_map(|(name, font)| Some((name, font?))).collect()
}

/// One file can hold all weights.
#[cfg(not(windows))]
fn semibold(mut font: FontData) -> FontData {
    use eframe::egui::epaint::text::VariationCoords;
    if font.variation_axes().iter().any(|a| a.tag == *b"wght") {
        font.tweak.coords = VariationCoords::new([(b"wght", 600.0)]);
    }
    font
}

pub fn all() -> FontDefinitions {
    let mut f = FontDefinitions::empty();
    f.font_data.extend(system().into_iter().map(|(name, font)| (name.to_string(), Arc::new(font))));
    #[cfg(not(windows))]
    {
        let font = FontData::from_static(egui_phosphor::Variant::Regular.font_bytes());
        f.font_data.insert("phosphor".into(), Arc::new(font));
    }
    let chain = |first: &[&str]| -> Vec<String> {
        let all = first.iter().chain(&["symbols", "cjk"]);
        all.filter(|n| f.font_data.contains_key(**n)).map(|n| n.to_string()).collect()
    };
    let (text, semi) = (chain(&["text"]), chain(&["semibold", "text"]));
    f.families.insert(FontFamily::Proportional, text.clone());
    f.families.insert(FontFamily::Monospace, text);
    f.families.insert(strong(), semi);
    f.families.insert(icons(), chain(&["fluent", "mdl2", "phosphor"]));
    f
}
