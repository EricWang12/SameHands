//! Turning Same Hands on and off. On a Mac it is one launch agent, which runs the engine as long as the user
//! is logged in, and one permission, which only the user can give. Neither needs an administrator.

use crate::{paths, status};
use samehands_host::switch::{Mode, Power, Wanted};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// The app, as the Mac knows it.
pub const BUNDLE: &str = "io.github.samehands";
/// The launch agent.
pub const AGENT: &str = "io.github.samehands.engine";
/// System Settings, where the user allows an app to change keys.
const PERMISSION: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Facts {
    /// The settings ask for something that a Mac does not do by itself.
    pub needed: bool,
    /// The engine starts when the user logs in.
    pub enabled: bool,
    /// What the engine says, and what it misses. `None` = it does not run.
    pub engine: Option<(Mode, String)>,
}

pub fn read_facts(wanted: &Wanted) -> Facts {
    Facts {
        needed: wanted.anything(),
        enabled: paths::agent().exists(),
        engine: status::ask(&paths::state_dir()),
    }
}

pub fn power(f: &Facts) -> Power {
    let Some((mode, why)) = &f.engine else {
        return match (f.needed, f.enabled) {
            (false, _) => Power::NotNeeded,
            (true, false) => Power::Off,
            (true, true) => Power::NotRunning,
        };
    };
    match (why.as_str(), mode) {
        ("permission", _) => Power::Steps { install: true, rival: false, restart: false },
        ("tap", _) => Power::NotRunning,
        (_, Mode::Paused) => Power::Paused,
        // Inactive: it is about to begin.
        (_, Mode::Active | Mode::Inactive | Mode::Shadow) => Power::On,
    }
}

/// How the system calls itself, and whether Same Hands knows it.
pub fn computer() -> (String, &'static str) {
    system(&run("sw_vers", &["-productVersion"]).unwrap_or_default())
}

fn system(version: &str) -> (String, &'static str) {
    (format!("macOS {}", version.trim()).trim().into(), "Detected, not tested")
}

/// Run the engine now and whenever the user logs in. Without the permission, show where it is given.
pub fn turn_on() -> Result<(), String> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("samehandsd");
    let (file, text) = (paths::agent(), agent(&program, &paths::log()));
    let written = std::fs::create_dir_all(file.parent().unwrap_or(Path::new("/")))
        .and_then(|()| std::fs::write(&file, text));
    written.map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    start()?;
    if engine().is_some_and(|(_, why)| why == "permission") {
        run("open", &[PERMISSION])?;
    }
    Ok(())
}

/// End the engine, now and for good. The user's shortcuts stay.
pub fn turn_off() -> Result<(), String> {
    stop()?;
    match std::fs::remove_file(paths::agent()) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

/// Start the engine, or start it again.
pub fn start() -> Result<(), String> {
    stop()?;
    let file = paths::agent();
    if !file.exists() {
        return Err("Same Hands is off. Turn it on first.".into());
    }
    // The Mac may still be busy with the end of the last one.
    let mut said = Ok(String::new());
    let is_loaded = within(Duration::from_secs(5), || {
        said = run("launchctl", &["bootstrap", &user()?, &file.to_string_lossy()]);
        Ok(said.is_ok())
    })?;
    if !is_loaded {
        return said.map(drop);
    }
    if !within(Duration::from_secs(5), || Ok(engine().is_some_and(|(_, why)| why != "start")))? {
        return Err(format!("The engine did not start. The reason is in {}", paths::log().display()));
    }
    Ok(())
}

/// End the engine until the user logs in again.
pub fn stop() -> Result<(), String> {
    // It fails when there is nothing to end.
    let _ = run("launchctl", &["bootout", &format!("{}/{AGENT}", user()?)]);
    match within(Duration::from_secs(5), || Ok(engine().is_none()))? {
        true => Ok(()),
        false => Err("An engine is still running. Was it started by hand?".into()),
    }
}

fn engine() -> Option<(Mode, String)> {
    status::ask(&paths::state_dir())
}

/// What launchd calls the desktop of this user.
fn user() -> Result<String, String> {
    run("id", &["-u"]).map(|id| format!("gui/{}", id.trim()))
}

fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
    match out.status.success() {
        true => Ok(String::from_utf8_lossy(&out.stdout).into()),
        false => Err(format!("{program}: {}", String::from_utf8_lossy(&out.stderr).trim())),
    }
}

/// Wait until it is so, but not longer than `limit`.
fn within(limit: Duration, mut is_so: impl FnMut() -> Result<bool, String>) -> Result<bool, String> {
    let end = Instant::now() + limit;
    while !is_so()? {
        if Instant::now() >= end {
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(true)
}

/// The launch agent. After a crash the Mac starts it again, but not when it ends by itself.
fn agent(program: &Path, log: &Path) -> String {
    let text = |p: &Path| p.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let (program, log) = (text(program), text(log));
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{AGENT}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{program}</string>
    </array>
    <key>AssociatedBundleIdentifiers</key>
    <string>{BUNDLE}</string>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
    <key>ProcessType</key>
    <string>Interactive</string>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
    <key>StandardErrorPath</key>
    <string>{log}</string>
</dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(mode: Mode, why: &str) -> Option<(Mode, String)> {
        Some((mode, why.into()))
    }

    fn working() -> Facts {
        Facts { needed: true, enabled: true, engine: says(Mode::Active, "") }
    }

    #[test]
    fn a_fresh_computer_is_off() {
        let fresh = Facts { enabled: false, engine: None, ..working() };
        assert_eq!(power(&fresh), Power::Off);
        assert_eq!(power(&Facts { needed: false, ..fresh }), Power::NotNeeded);
    }

    #[test]
    fn on_needs_the_engines_word() {
        assert_eq!(power(&working()), Power::On);
        assert_eq!(power(&Facts { engine: says(Mode::Paused, ""), ..working() }), Power::Paused);
        // Started by hand, it is on until it ends.
        assert_eq!(power(&Facts { enabled: false, ..working() }), Power::On);
        assert_eq!(power(&Facts { engine: None, ..working() }), Power::NotRunning);
        // The Mac gives it no keys, whatever the reason is.
        assert_eq!(power(&Facts { engine: says(Mode::Inactive, "tap"), ..working() }), Power::NotRunning);
        assert_eq!(power(&Facts { engine: says(Mode::Inactive, "start"), ..working() }), Power::On);
    }

    #[test]
    fn the_permission_is_a_step_of_its_own() {
        let f = Facts { engine: says(Mode::Inactive, "permission"), ..working() };
        assert_eq!(power(&f), Power::Steps { install: true, rival: false, restart: false });
    }

    #[test]
    fn the_agent_starts_the_program_where_it_is() {
        let text = agent(
            Path::new("/Users/a/R&D <1>/Same Hands.app/Contents/MacOS/samehandsd"),
            Path::new("/l.log"),
        );
        assert!(text.contains(
            "<string>/Users/a/R&amp;D &lt;1&gt;/Same Hands.app/Contents/MacOS/samehandsd</string>"
        ));
        assert!(text.contains("<string>/l.log</string>") && text.contains(AGENT) && text.contains(BUNDLE));
        // Every key has its value, and what opens is closed.
        for tag in ["dict", "array", "string", "key", "plist"] {
            let count = |t: String| text.matches(&t).count();
            assert_eq!(
                count(format!("<{tag}>")) + count(format!("<{tag} ")),
                count(format!("</{tag}>")),
                "{tag}"
            );
        }
    }

    #[test]
    fn the_system_has_a_name() {
        assert_eq!(system("15.5\n"), ("macOS 15.5".into(), "Detected, not tested"));
        assert_eq!(system(""), ("macOS".into(), "Detected, not tested"));
    }
}
