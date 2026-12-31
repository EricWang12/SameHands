//! The window's computer: a Mac.

use super::behind::Behind;
use super::{Computer, Host, Job, Snapshot};
use samehands_config::terminals::Front;
use samehands_config::{AdvisoryFacts, HostFacts, builtin};
use samehands_core::Os;
use samehands_core::config::KeyboardProfile;
use samehands_host::configio::{self, ConfigRoot};
use samehands_host::record::Recorded;
use samehands_host::switch::{Mode, Wanted};
use samehands_mac::record::Recording;
use samehands_mac::setup::{self, Facts, power};
use samehands_mac::sys::{self, App, Watch};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

/// What the facts say to the window.
pub fn snapshot(facts: &Facts, computer: Computer) -> Snapshot {
    let working = matches!(&facts.engine, Some((Mode::Active, _)));
    Snapshot {
        power: power(facts),
        working,
        rival: false,
        apple_keyboard: None,
        keyboards: Vec::new(),
        computer,
    }
}

pub struct Mac {
    root: ConfigRoot,
    behind: Behind,
    recording: Option<Recording>,
    watch: Option<(Receiver<Front>, Watch)>,
}

impl Mac {
    pub fn new(root: ConfigRoot, wake: impl Fn() + Send + Sync + 'static) -> Mac {
        let (name, note) = setup::computer();
        let computer = Computer { name, note };
        let look = move |wanted: &Wanted| snapshot(&setup::read_facts(wanted), computer.clone());
        Mac { root, behind: Behind::start(Arc::new(wake), look), recording: None, watch: None }
    }
}

/// The settings know an app by its bundle.
fn front(app: App) -> Option<Front> {
    let other = app.pid as u32 != std::process::id() && !app.id.is_empty();
    other.then(|| Front { name: app.name, class: app.id, ..Front::default() })
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    Command::new(program).args(args).spawn().map(drop).map_err(|e| format!("{program}: {e}"))
}

impl Host for Mac {
    fn snapshot(&self) -> Option<Snapshot> {
        self.behind.snapshot()
    }

    fn set_wanted(&mut self, wanted: &Wanted) {
        self.behind.set_wanted(wanted);
    }

    fn turn_on(&mut self) {
        let root = self.root.clone();
        self.behind.run(move || {
            configio::ensure_starter(&root, builtin::starter(Os::Macos))?;
            setup::turn_on()
        });
    }

    fn turn_off(&mut self) {
        self.behind.run(setup::turn_off);
    }

    fn job(&self) -> Job {
        self.behind.job()
    }

    fn clear_job(&mut self) {
        self.behind.clear_job();
    }

    fn open_rival(&mut self) -> Result<(), String> {
        Err("Another program changes the same keys. Stop it, then try again.".into())
    }

    fn restart(&mut self) -> Result<(), String> {
        run("osascript", &["-e", "tell application \"System Events\" to restart"])
    }

    fn open_in_editor(&mut self, file: &Path) {
        let _ = run("open", &["-t", &file.to_string_lossy()]);
    }

    fn open_page(&mut self, page: &str) -> Result<(), String> {
        run("open", &[page])
    }

    fn open_apps(&mut self) -> Vec<Front> {
        sys::apps().into_iter().filter_map(front).collect()
    }

    fn record(&mut self, keyboard: &KeyboardProfile) -> Result<(), String> {
        self.recording = None;
        let (facts, none) = (HostFacts::on(Os::Macos), AdvisoryFacts::default());
        let read = configio::read_plain;
        let live = configio::load_and_compile(&self.root, read, &facts, &none, 1, false, None).output;
        let wake = self.behind.wake.clone();
        self.recording =
            Some(Recording::start(keyboard.clone(), live.config.below_hook.clone(), move || wake())?);
        Ok(())
    }

    fn recorded(&mut self) -> Option<Recorded> {
        self.recording.as_ref()?.poll()
    }

    fn stop_recording(&mut self) {
        self.recording = None;
    }

    fn watch_front(&mut self, _: Vec<String>) {
        let (tell, seen) = channel();
        let wake = self.behind.wake.clone();
        let watch = sys::watch_front(move |app| {
            if let Some(f) = front(app) {
                let _ = tell.send(f);
                wake();
            }
        });
        self.watch = Some((seen, watch));
    }

    fn front(&mut self) -> Option<Front> {
        self.watch.as_ref()?.0.try_iter().last()
    }

    fn stop_watching(&mut self) {
        self.watch = None;
    }
}
