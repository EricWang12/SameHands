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

/// A font, and what it is for: "text", "semibold", "symbols" (⌘ ⌥ ⌃ ⇧), what people write in other
/// scripts, or pictures.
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
        ("korean", "malgun.ttf"),
        ("thai", "LeelawUI.ttf"),
        // Its name changed with a version of Windows 11.
        ("indic", "Nirmala.ttf"),
        ("indic", "Nirmala.ttc"),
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
        let said = ask("fc-match", &["-f", "%{file}\n%{index}\n%{lang}", pattern])?;
        let mut said = said.lines();
        let (file, index, languages) = (said.next()?, said.next()?, said.next().unwrap_or_default());
        // It names the closest font even if none has the language.
        if let Some((_, language)) = pattern.split_once(":lang=")
            && !languages.split('|').any(|l| l == language)
        {
            return None;
        }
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
        let all = first.iter().chain(&["symbols", "cjk", "korean", "thai", "indic"]);
        all.filter(|n| f.font_data.contains_key(**n)).map(|n| n.to_string()).collect()
    };
    let (text, semi) = (chain(&["text"]), chain(&["semibold", "text"]));
    f.families.insert(FontFamily::Proportional, text.clone());
    f.families.insert(FontFamily::Monospace, text);
    f.families.insert(strong(), semi);
    f.families.insert(icons(), chain(&["fluent", "mdl2", "phosphor"]));
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::FontId;
    use eframe::egui::epaint::text::{Fonts, TextOptions};
    use samehands_config::builtin::starter;
    use samehands_config::shortcuts::library;
    use samehands_core::Os;

    /// All that the window writes besides ASCII. Everything else is a picture (`icons`), because the fonts
    /// for text are those of the system, and no two systems have the same.
    const SIGNS: &str = "·’“”•…←↑→↓⇧⇪⌃⌘⌥";

    fn foreign(text: &str) -> String {
        text.chars().filter(|c| !c.is_ascii() && !SIGNS.contains(*c)).collect()
    }

    /// A source file without its comments and its tests.
    fn written(source: &str) -> String {
        let code = source.split("#[cfg(test)]\nmod tests").next().unwrap_or_default();
        code.lines().map(|l| l.split("//").next().unwrap_or_default()).collect()
    }

    fn sources(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            match e.path() {
                p if p.is_dir() => sources(&p, out),
                p if p.extension().is_some_and(|x| x == "rs") => out.push(p),
                _ => {}
            }
        }
    }

    /// A ✕ was once written as text. Windows and Ubuntu have it in their fonts, a Mac has not.
    #[test]
    fn the_window_writes_only_signs_that_every_system_has() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut files = Vec::new();
        for name in ["samehands-settings", "samehands-config", "samehands-core", "samehands-host"] {
            sources(&crates.join(name).join("src"), &mut files);
        }
        assert!(files.len() > 40, "{files:?}");
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap().replace("\r\n", "\n");
            assert_eq!(foreign(&written(&text)), "", "{}: use a picture from icons.rs", f.display());
        }
        // What the shipped shortcuts and apps are called.
        for os in Os::ALL {
            for r in library(starter(os), os).rows {
                let text = [r.title, r.place, r.result, r.note.unwrap_or_default()].concat();
                assert_eq!(foreign(&text), "", "{os:?}: {text}");
            }
        }
    }

    /// What people write in their own language is no row of boxes, if the system has a font for it.
    #[test]
    fn people_see_what_they_write() {
        let all = all();
        let found: Vec<String> = all.font_data.keys().cloned().collect();
        let mut fonts = Fonts::new(TextOptions::default(), all);
        let texts = [
            ("cjk", "粘贴不了"),
            ("korean", "붙여넣기가 안 돼요"),
            ("thai", "วางไม่ได้"),
            ("indic", "चिपकाना ஒட்டு"),
        ];
        for (name, text) in texts.into_iter().filter(|(name, _)| found.iter().any(|f| f == name)) {
            let font = FontId::proportional(14.0);
            assert!(fonts.with_pixels_per_point(1.0).has_glyphs(&font, text), "{name}: {text}");
        }
    }

    /// All at once, so that one look at a failed run on another system is enough.
    #[test]
    fn this_system_can_write_all_the_signs() {
        let mut fonts = Fonts::new(TextOptions::default(), all());
        for family in [FontFamily::Proportional, strong()] {
            let font = FontId::new(14.0, family.clone());
            let missing: String =
                SIGNS.chars().filter(|c| !fonts.with_pixels_per_point(1.0).has_glyph(&font, *c)).collect();
            assert_eq!(missing, "", "{family:?}");
        }
    }
}
