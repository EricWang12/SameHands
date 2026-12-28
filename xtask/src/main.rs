//! `cargo xtask <cmd>`.
//!
//! - `ci`: fmt check, clippy -D warnings, tests, wasm32 build of core + config, dependency
//!   graph rules, docs TOML syntax.
//! - `graph`: the dependency rules alone.
//! - `docs-toml`: the TOML in the docs alone.
//! - `notices <target> <file>`: the licences of what our programs contain there.
#![forbid(unsafe_code)]

mod notices;

use std::process::{Command, ExitCode};

fn run(name: &str, cmd: &mut Command) -> bool {
    println!("==> {name}");
    match cmd.status() {
        Ok(s) if s.success() => true,
        Ok(s) => {
            eprintln!("xtask: {name} failed ({s})");
            false
        }
        Err(e) => {
            eprintln!("xtask: cannot run {name}: {e}");
            false
        }
    }
}

fn cargo() -> Command {
    Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
}

/// What calls an operating system. Only the crate for that system uses it.
const SYSTEM: [&str; 9] =
    ["windows-sys", "windows", "rustix", "nix", "libc", "zbus", "ksni", "objc2", "core-graphics"];
/// The crates for one system each.
const BACKENDS: [&str; 3] = ["samehands-win", "samehands-linux", "samehands-mac"];
/// Nothing here goes online.
const NETWORK: [&str; 6] = ["reqwest", "hyper", "ureq", "rustls", "native-tls", "curl"];

/// Dependency rules (§0.3): core depends on nothing in the workspace, config only on core, host on these
/// two; only the crate for a system calls it; no networking crate anywhere.
fn graph() -> bool {
    println!("==> graph");
    let out = match cargo().args(["metadata", "--format-version", "1", "--locked"]).output() {
        Ok(o) if o.status.success() => o.stdout,
        _ => {
            eprintln!("xtask: cargo metadata failed");
            return false;
        }
    };
    let text = String::from_utf8_lossy(&out);
    // A light parse: find each workspace package's dependency names.
    let mut ok = true;
    let above_core = ["samehands-config", "samehands-host"];
    let rules: [(&str, Vec<&[&str]>); 11] = [
        ("samehands-core", vec![&above_core, &BACKENDS, &SYSTEM]),
        ("samehands-config", vec![&above_core[1..], &BACKENDS, &SYSTEM]),
        ("samehands-host", vec![&BACKENDS, &SYSTEM]),
        ("samehands-testkit", vec![&BACKENDS, &SYSTEM]),
        ("samehands-daemon", vec![&SYSTEM]),
        ("samehands-cli", vec![&SYSTEM]),
        ("samehands-settings", vec![&SYSTEM]),
        ("samehands-win", vec![&BACKENDS[1..]]),
        ("samehands-linux", vec![&["samehands-win", "samehands-mac"]]),
        ("samehands-mac", vec![&BACKENDS[..2]]),
        // The e2e driver may use windows-sys (it injects input and enumerates windows) but must not
        // link samehands-win: it drives the real binaries as subprocesses.
        ("samehands-e2e", vec![&BACKENDS]),
    ];
    for (pkg, banned) in rules {
        // Its own entry, not a place where another package names it.
        let marker = format!("\"name\":\"{pkg}\",\"version\":");
        let Some(start) = text.find(&marker) else {
            eprintln!("xtask graph: there is no {pkg}");
            ok = false;
            continue;
        };
        let rest = &text[start..];
        let deps_start = rest.find("\"dependencies\":[").map(|i| i + 16).unwrap_or(0);
        let deps_end = rest[deps_start..].find("],\"targets\"").map(|i| deps_start + i).unwrap_or(rest.len());
        let deps = &rest[deps_start..deps_end];
        for b in banned.into_iter().flatten().chain(&NETWORK) {
            if deps.contains(&format!("\"name\":\"{b}\"")) {
                eprintln!("xtask graph: {pkg} must not depend on {b}");
                ok = false;
            }
        }
    }
    if ok {
        println!("    dependency rules hold");
    }
    ok
}

/// Every fenced ```toml block under docs/ must be valid TOML 1.0 (`# kind: foreign` included).
fn docs_toml() -> bool {
    println!("==> docs-toml (every block loaded through samehands-config)");
    let mut ok = true;
    let mut count = 0;
    let mut stack = vec![std::path::PathBuf::from("docs")];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if p.extension().and_then(|x| x.to_str()) != Some("md") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            let mut in_block = false;
            let mut block = String::new();
            let mut start_line = 0;
            for (i, line) in text.lines().enumerate() {
                if !in_block && line.trim_start().starts_with("```toml") {
                    in_block = true;
                    block.clear();
                    start_line = i + 1;
                } else if in_block && line.trim_start().starts_with("```") {
                    in_block = false;
                    count += 1;
                    if let Err(e) = check_block(&block) {
                        eprintln!("xtask docs-toml: {}:{start_line}: {e}", p.display());
                        ok = false;
                    }
                } else if in_block {
                    block.push_str(line);
                    block.push('\n');
                }
            }
        }
    }
    println!("    {count} blocks checked");
    ok
}

/// config-spec §11.4: a block is loaded through samehands-config as the file kind named by a
/// `# kind:` line among its leading comments (default `user`) and fails on any error diagnostic;
/// `# expect: SH<code>[, …]` inverts the check; `# kind: foreign` is checked for syntax only.
fn check_block(block: &str) -> Result<(), String> {
    use samehands_config::{AdvisoryFacts, FileKind, HostFacts, SourceFile, builtin, compile};
    let mut kind = "user".to_string();
    let mut expect: Vec<String> = Vec::new();
    for line in block.lines() {
        let l = line.trim();
        if !l.starts_with('#') {
            if l.is_empty() {
                continue;
            }
            break;
        }
        if let Some(k) = l.strip_prefix("# kind:") {
            kind = k.trim().to_string();
        }
        if let Some(e) = l.strip_prefix("# expect:") {
            expect.extend(e.split(',').map(|c| c.trim().to_string()).filter(|c| !c.is_empty()));
        }
    }
    if let Err(errs) = toml::de::DeTable::parse(block) {
        return Err(format!("TOML syntax: {}", errs.message()));
    }
    if kind == "foreign" {
        return Ok(());
    }
    let fk = match kind.as_str() {
        "builtin" => FileKind::Builtin,
        "user" => FileKind::User,
        "machine" => FileKind::Machine,
        "local" => FileKind::Local,
        other => return Err(format!("unknown `# kind: {other}`")),
    };
    let name = "docs-block.toml";
    let mut files = builtin::sources();
    files.push(SourceFile::new(name, fk, block));
    // Compile against the default map being active (as on a set-up machine).
    let probe = compile(&builtin::sources(), &HostFacts::default(), &AdvisoryFacts::default(), 1, false);
    let facts = HostFacts { active_map: Some(probe.keyboard.desired_map.clone()), ..HostFacts::default() };
    let out = compile(&files, &facts, &AdvisoryFacts::default(), 1, false);
    let mine: Vec<&samehands_config::Diag> = out.diagnostics.iter().filter(|d| d.file == name).collect();
    if !expect.is_empty() {
        let missing: Vec<&String> =
            expect.iter().filter(|c| !mine.iter().any(|d| d.code == c.as_str())).collect();
        if !missing.is_empty() {
            let got: Vec<&str> = mine.iter().map(|d| d.code).collect();
            return Err(format!("expected {missing:?}, got {got:?}"));
        }
        return Ok(());
    }
    let errors: Vec<String> = mine.iter().filter(|d| d.is_error()).map(|d| d.to_string()).collect();
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().map(|p| p.to_path_buf());
    if let Some(r) = root {
        let _ = std::env::set_current_dir(r);
    }
    let ok = match args.first().map(String::as_str) {
        Some("ci") => {
            let mut ok = true;
            ok &= run("fmt", cargo().args(["fmt", "--all", "--check"]));
            ok &= run(
                "clippy",
                cargo().args(["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]),
            );
            ok &= run("test", cargo().args(["test", "--workspace"]));
            ok &= run(
                "wasm32 build of core + config",
                cargo().args([
                    "build",
                    "-p",
                    "samehands-core",
                    "-p",
                    "samehands-config",
                    "--target",
                    "wasm32-unknown-unknown",
                ]),
            );
            ok &= graph();
            ok &= docs_toml();
            ok
        }
        Some("graph") => graph(),
        Some("docs-toml") => docs_toml(),
        Some("notices") if args.len() == 3 => match notices::write(&args[1], args[2].as_ref()) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("xtask notices: {e}");
                false
            }
        },
        _ => {
            eprintln!("usage: cargo xtask <ci|graph|docs-toml|notices <target> <file>>");
            false
        }
    };
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
