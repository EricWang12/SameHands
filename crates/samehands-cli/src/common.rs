//! What the commands do the same way on every system.

use clap::{Subcommand, ValueEnum};
use samehands_config::explain::{self, ContextSel};
use samehands_config::{Diag, Severity, builtin, summarize};
use samehands_host::configio::{ConfigRoot, Loaded};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum Format {
    Human,
    Json,
}

#[derive(Subcommand)]
pub enum DataCmd {
    /// Write every built-in data file to <dir> (refuses a non-empty directory).
    Dump { dir: PathBuf },
}

#[derive(Subcommand)]
pub enum ConfigCmd {
    /// Print the config root and how it was chosen.
    Path,
}

/// Where the lines go: to the screen, or into a text for the program that asked.
#[derive(Default)]
pub struct Out {
    pub buf: Option<String>,
}

impl Out {
    pub fn line(&mut self, s: impl AsRef<str>) {
        match &mut self.buf {
            Some(b) => {
                b.push_str(s.as_ref());
                b.push('\n');
            }
            None => {
                use std::io::Write;
                // A closed pipe (`samehands status | head`) is not an error worth a panic.
                let _ = writeln!(std::io::stdout(), "{}", s.as_ref());
            }
        }
    }
}

/// `global`, `group:<id>`, or nothing.
pub fn context(name: Option<&str>) -> Result<ContextSel, String> {
    match name {
        None | Some("global") => Ok(ContextSel::Global),
        Some(c) => match c.strip_prefix("group:") {
            Some(g) => Ok(ContextSel::Group(g.to_string())),
            None => Err(format!("--context must be `global` or `group:<id>`, not `{c}`")),
        },
    }
}

/// `map` = the state of the keyboard map, in words.
pub fn explain(loaded: &Loaded, chord: &str, sel: &ContextSel, all: bool, map: &str, out: &mut Out) -> i32 {
    match explain::explain(&loaded.output, chord, sel, all, map) {
        Ok(s) => {
            out.line(s.trim_end());
            0
        }
        Err(e) => {
            out.line(format!("samehands explain: {e}"));
            1
        }
    }
}

fn snippet(root: &ConfigRoot, file: &str, line: u32) -> Option<String> {
    if line == 0 || file.starts_with("data/") {
        return None;
    }
    let text = std::fs::read_to_string(root.path.join(file)).ok()?;
    text.lines().nth(line as usize - 1).map(|l| l.trim_end().to_string())
}

/// `facts` = what else about the computer the answer depends on.
pub fn check(
    root: &ConfigRoot,
    loaded: &Loaded,
    facts: impl FnOnce() -> String,
    format: Format,
    deny_warnings: bool,
    out: &mut Out,
) -> i32 {
    let diags: Vec<Diag> = loaded.all_diags().cloned().collect();
    let sum = summarize(&diags);
    if format == Format::Json {
        for d in &diags {
            out.line(d.to_json());
        }
        out.line(format!(
            "{{\"summary\":{{\"errors\":{},\"warnings\":{},\"info\":{}}}}}",
            sum.errors, sum.warnings, sum.info
        ));
    } else {
        out.line(format!("config root  {} ({})", root.path.display(), root.chosen_by));
        out.line(format!("host facts   {}", facts()));
        for d in &diags {
            out.line(d.to_string());
            if let Some(s) = snippet(root, &d.file, d.line) {
                out.line(format!("    | {s}"));
            }
        }
        out.line(format!("summary      {} errors, {} warnings, {} info", sum.errors, sum.warnings, sum.info));
    }
    if sum.errors > 0 {
        1
    } else if deny_warnings && diags.iter().any(|d| d.severity == Severity::Warning) {
        2
    } else {
        0
    }
}

/// `writes_it` = the command that makes a missing file.
pub fn config_path(root: &ConfigRoot, writes_it: &str, out: &mut Out) {
    out.line(format!("config root   {} ({})", root.path.display(), root.chosen_by));
    let user = root.path.join("samehands.toml");
    let missing = if user.exists() { String::new() } else { format!("  (missing: run `{writes_it}`)") };
    out.line(format!("user file     {}{missing}", user.display()));
    match &root.overlay {
        Some(o) => out.line(format!(
            "overlay       {}",
            root.path.join("machines").join(format!("{o}.toml")).display()
        )),
        None => out.line("overlay       (none)"),
    }
}

pub fn data_dump(dir: &Path, out: &mut Out) -> i32 {
    if dir.exists() && std::fs::read_dir(dir).map(|mut d| d.next().is_some()).unwrap_or(false) {
        out.line(format!("{} is not empty; choose an empty or new directory", dir.display()));
        return 1;
    }
    for (name, text) in builtin::FILES {
        let rel = name.strip_prefix("data/").unwrap_or(name);
        let p = dir.join(rel);
        if let Some(parent) = p.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            out.line(format!("cannot create {}: {e}", parent.display()));
            return 1;
        }
        if let Err(e) = std::fs::write(&p, text) {
            out.line(format!("cannot write {}: {e}", p.display()));
            return 1;
        }
        out.line(format!("wrote {}", p.display()));
    }
    0
}
