//! The window's PC: Windows itself.

use super::behind::{Behind, within};
use super::{Computer, Host, Job, Snapshot};
use samehands_config::AdvisoryFacts;
use samehands_config::terminals::Front;
use samehands_core::config::KeyboardProfile;
use samehands_host::configio::ConfigRoot;
use samehands_host::record::Recorded;
use samehands_host::switch::{Mode, Wanted};
use samehands_win::capture::Capture;
use samehands_win::front::Watch;
use samehands_win::switch::{Facts, power, read_facts};
use samehands_win::{apps, browser, configio, devices, elevate, engine_state, paths, scancode_map, util};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

/// What the facts say to the window. `build` = of Windows; 0 = unknown.
pub fn snapshot(facts: &Facts, apple_keyboard: Option<&'static str>, build: u32) -> Snapshot {
    let (name, note) = match build {
        0 => ("Windows", "Detected"),
        1..22000 => ("Windows 10", "Detected, not tested"),
        _ => ("Windows 11", "Detected, supported"),
    };
    Snapshot {
        power: power(facts),
        working: facts.installed && facts.running && facts.engine == Some(Mode::Active),
        rival: facts.powertoys,
        apple_keyboard,
        keyboards: Vec::new(),
        computer: Computer { name: name.into(), note },
    }
}

pub struct Windows {
    root: ConfigRoot,
    behind: Behind,
    capture: Option<Capture>,
    watch: Option<Watch>,
}

impl Windows {
    /// `wake` asks for a repaint; it is called from other threads.
    pub fn new(root: ConfigRoot, wake: impl Fn() + Send + Sync + 'static) -> Windows {
        let build = util::windows_build().unwrap_or(0);
        let look = move |wanted: &Wanted| {
            let apple_keyboard = devices::keyboards().iter().find(|k| k.apple).map(|k| k.transport);
            snapshot(&read_facts(wanted), apple_keyboard, build)
        };
        Windows { root, behind: Behind::start(Arc::new(wake), look), capture: None, watch: None }
    }

    fn elevated(&mut self, command: &'static str) {
        let root = self.root.clone();
        self.behind.run(move || {
            run_cli(command, &root)?;
            if command == "turn-on" {
                // It was started a moment ago. Until it answers, it would look as if it had been closed.
                within(Duration::from_secs(5), || engine_state::read().is_some());
            }
            Ok(())
        });
    }
}

/// `samehands.exe <command>` next to this program, as administrator.
fn run_cli(command: &str, root: &ConfigRoot) -> Result<(), String> {
    let cli = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("samehands.exe");
    if !cli.exists() {
        // The usual reason: opened from inside the downloaded zip, where Windows unpacks one file.
        return Err("samehands.exe is missing next to this app. If you opened the app inside the zip, unzip the whole folder first.".into());
    }
    if command == "turn-on" {
        configio::ensure_starter(root)?;
    }
    // The other process may run as another administrator: tell it whose settings these are.
    let args = [command.to_string(), "--config".into(), root.path.to_string_lossy().into_owned()];
    match elevate::run_elevated_exe(&cli, &args) {
        Ok((0, _)) => Ok(()),
        Ok((_, text)) => Err(last_words(&text)),
        Err(_) => Err("Windows did not get your permission, so nothing was changed.".into()),
    }
}

/// The end of a failed command's output, where it says what went wrong.
fn last_words(text: &str) -> String {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    match lines.as_slice() {
        [] => "It stopped without saying why.".into(),
        all => all[all.len().saturating_sub(3)..].join("\n"),
    }
}

/// A console program without its console window.
fn quietly(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let r = Command::new(program).args(args).creation_flags(CREATE_NO_WINDOW).spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

impl Host for Windows {
    fn snapshot(&self) -> Option<Snapshot> {
        self.behind.snapshot()
    }

    fn set_wanted(&mut self, wanted: &Wanted) {
        self.behind.set_wanted(wanted);
    }

    fn turn_on(&mut self) {
        self.elevated("turn-on");
    }

    fn turn_off(&mut self) {
        self.elevated("turn-off");
    }

    fn job(&self) -> Job {
        self.behind.job()
    }

    fn clear_job(&mut self) {
        self.behind.clear_job();
    }

    fn open_rival(&mut self) -> Result<(), String> {
        let exe = [paths::local_appdata(), paths::program_files()]
            .map(|d| d.join("PowerToys").join("PowerToys.exe"))
            .into_iter()
            .find(|p| p.exists())
            .ok_or("PowerToys was not found. Open it from the Start menu.")?;
        quietly(exe, &["--open-settings=KBM"])
    }

    fn restart(&mut self) -> Result<(), String> {
        // Without /f: a program with unsaved work can still say no.
        quietly("shutdown.exe", &["/r", "/t", "0"])
    }

    fn open_in_editor(&mut self, file: &Path) {
        let _ = quietly("notepad.exe", &[&file.to_string_lossy()]);
    }

    fn open_page(&mut self, page: &str) -> Result<(), String> {
        browser::open(page)
    }

    fn open_apps(&mut self) -> Vec<Front> {
        let front = |a: apps::OpenApp| Front { name: a.name, exe: a.exe, ..Front::default() };
        apps::open_apps().into_iter().map(front).collect()
    }

    fn record(&mut self, keyboard: &KeyboardProfile) -> Result<(), String> {
        self.capture = None;
        // Which physical key a scan code stands for depends on the map Windows has loaded now.
        let host = scancode_map::host_facts(None, None);
        let none = AdvisoryFacts::default();
        let live = configio::load_and_compile(&self.root, &host, &none, 1, false, None).output;
        let wake = self.behind.wake.clone();
        let below = live.config.below_hook.clone();
        self.capture = Some(Capture::start(keyboard.clone(), below, move || wake())?);
        Ok(())
    }

    fn recorded(&mut self) -> Option<Recorded> {
        self.capture.as_ref()?.poll()
    }

    fn stop_recording(&mut self) {
        self.capture = None;
    }

    fn watch_front(&mut self, clear: Vec<String>) {
        let wake = self.behind.wake.clone();
        self.watch = Some(Watch::start(clear, move || wake()));
    }

    fn front(&mut self) -> Option<Front> {
        self.watch.as_ref()?.poll()
    }

    fn stop_watching(&mut self) {
        self.watch = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_told_by_its_last_lines() {
        assert_eq!(last_words("a\n\nb\nc\nd\n"), "b\nc\nd");
        assert_eq!(last_words("  only \n"), "only");
        assert!(!last_words("").is_empty());
    }
}
