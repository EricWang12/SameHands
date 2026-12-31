//! The licences of everything that is built into our programs, as every package carries them.

use serde_json::Value;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::process::Command;

const PROGRAMS: [&str; 6] = ["-p", "samehands-daemon", "-p", "samehands-cli", "-p", "samehands-settings"];
const APACHE: &str = "Used under Apache-2.0: see LICENSE-APACHE.";
const BOOST: &str =
    "Used under BSL-1.0 (https://www.boost.org/LICENSE_1_0.txt): compiled programs may go without it.";

/// What packages took from elsewhere without its licence.
const WITHIN: [(&str, &str, &str); 2] = [
    ("accesskit", "parts come from Chromium and Flutter", "scripts/LICENSE.chromium"),
    ("egui-phosphor", "its pictures are Phosphor Icons", "scripts/LICENSE.phosphor"),
];

struct Package {
    name: String,
    /// Its name, version, licence and place.
    label: String,
    license: String,
    authors: String,
    /// What the licence files in it say.
    texts: Vec<String>,
}

pub fn write(target: &str, file: &Path) -> Result<(), String> {
    let mut packages = packages(target)?;
    for (name, what, licence) in WITHIN {
        if packages.iter().any(|p| p.name == name) {
            let text = std::fs::read_to_string(licence).map_err(|e| format!("{licence}: {e}"))?;
            packages.push(Package {
                name: name.into(),
                label: format!("{name}: {what}"),
                license: String::new(),
                authors: String::new(),
                texts: vec![plain(&text)],
            });
        }
    }
    std::fs::write(file, text(&packages)?).map_err(|e| format!("{}: {e}", file.display()))
}

fn plain(text: &str) -> String {
    text.replace('\r', "").trim().to_string()
}

/// Each licence once, below the names of everything that comes with it.
fn text(packages: &[Package]) -> Result<String, String> {
    let mut texts: Vec<(&str, BTreeSet<String>)> = Vec::new();
    let mut add = |text, label| match texts.iter_mut().find(|(t, _)| *t == text) {
        Some((_, labels)) => drop(labels.insert(label)),
        None => texts.push((text, BTreeSet::from([label]))),
    };
    for p in packages {
        if p.texts.is_empty() {
            // Several leave the file out; their projects offer Apache-2.0, which every package of ours has.
            let instead = if p.license.contains("Apache-2.0") {
                APACHE
            } else if p.license.contains("BSL-1.0") {
                BOOST
            } else {
                return Err(format!("{} has no licence file", p.label));
            };
            add(instead, format!("{}, by {}", p.label, p.authors));
        }
        for text in &p.texts {
            add(text, p.label.clone());
        }
    }
    let mut said = "Same Hands contains the following software. The standard library of Rust \
                    (https://www.rust-lang.org) is part of it too, under Apache-2.0.\n"
        .to_string();
    for (text, labels) in texts {
        let labels = labels.into_iter().collect::<Vec<_>>().join("\n");
        said += &format!("\n{}\n{labels}\n{}\n{text}\n", "=".repeat(100), "-".repeat(100));
    }
    Ok(said)
}

fn said(cmd: &mut Command) -> Result<String, String> {
    let out = cmd.output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

/// What the programs contain on this target.
fn packages(target: &str) -> Result<Vec<Package>, String> {
    let tree =
        ["tree", "--locked", "-e", "normal", "--prefix", "none", "--format", "{p}", "--target", target];
    let used = said(crate::cargo().args(tree).args(PROGRAMS))?;
    let used: HashSet<String> =
        used.lines().map(|l| l.split(' ').take(2).collect::<Vec<_>>().join(" ")).collect();
    let all = ["metadata", "--format-version", "1", "--locked", "--filter-platform", target];
    let all: Value = serde_json::from_str(&said(crate::cargo().args(all))?).map_err(|e| e.to_string())?;
    let word = |p: &Value, key: &str| p[key].as_str().unwrap_or_default().to_string();
    let mut packages = Vec::new();
    for p in all["packages"].as_array().into_iter().flatten() {
        let (name, version, license) = (word(p, "name"), word(p, "version"), word(p, "license"));
        if p["source"].is_null() || !used.contains(&format!("{name} v{version}")) {
            continue;
        }
        let folder = Path::new(p["manifest_path"].as_str().unwrap_or_default()).parent();
        let mut texts = Vec::new();
        for file in folder.and_then(|f| f.read_dir().ok()).into_iter().flatten().flatten() {
            let named = file.file_name().to_string_lossy().to_lowercase();
            let is_one =
                ["license", "licence", "copying", "notice", "unlicense"].iter().any(|s| named.starts_with(s));
            if is_one && file.path().is_file() {
                let text = std::fs::read(file.path()).map_err(|e| e.to_string())?;
                texts.push((named, plain(&String::from_utf8_lossy(&text))));
            }
        }
        texts.sort();
        let authors: Vec<&str> =
            p["authors"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        packages.push(Package {
            label: format!("{name} {version} ({license}) {}", word(p, "repository")),
            name,
            license,
            authors: authors.join(", "),
            texts: texts.into_iter().map(|(_, t)| t).collect(),
        });
    }
    packages.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(packages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(name: &str, license: &str, texts: &[&str]) -> Package {
        Package {
            name: name.into(),
            label: format!("{name} 1.0.0 ({license}) https://example.org/{name}"),
            license: license.into(),
            authors: "Ada, Bob".into(),
            texts: texts.iter().map(|t| t.to_string()).collect(),
        }
    }

    #[test]
    fn packages_with_the_same_licence_share_its_text() {
        let some = [
            package("one", "MIT", &["You may."]),
            package("two", "MIT OR Apache-2.0", &["Apache text", "You may."]),
        ];
        let said = text(&some).unwrap();
        assert_eq!(said.matches("You may.").count(), 1);
        let shared = said.split(&"=".repeat(100)).find(|part| part.contains("You may.")).unwrap();
        assert!(shared.contains("one 1.0.0") && shared.contains("two 1.0.0"), "{shared}");
        assert!(said.contains("The standard library of Rust"));
    }

    #[test]
    fn a_package_without_a_licence_file_needs_one_that_we_have() {
        let said = text(&[package("bare", "MIT OR Apache-2.0", &[])]).unwrap();
        assert!(said.contains("bare 1.0.0 (MIT OR Apache-2.0) https://example.org/bare, by Ada, Bob"));
        assert!(said.contains(APACHE));
        assert!(text(&[package("bare", "BSL-1.0", &[])]).unwrap().contains(BOOST));
        let e = text(&[package("bare", "MIT", &[])]).unwrap_err();
        assert!(e.contains("bare"), "{e}");
    }
}
