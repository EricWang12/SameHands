//! The window's computer: a Linux desktop.

use super::behind::{Behind, Wake};
use super::{Computer, Host, Job, Snapshot};
use samehands_config::terminals::Front;
use samehands_config::{AdvisoryFacts, HostFacts, builtin};
use samehands_core::Os;
use samehands_core::config::KeyboardProfile;
use samehands_host::configio::{self, ConfigRoot};
use samehands_host::keyboards::FoundKeyboard;
use samehands_host::record::Recorded;
use samehands_host::switch::{Mode, Power, Wanted};
use samehands_linux::client::{Engine, Recording};
use samehands_linux::setup::{self, Facts, power};
use samehands_linux::shell::{self, App, Shell};
use samehands_linux::{bus, keyboards};
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{Receiver, channel};

/// What the facts say to the window.
pub fn snapshot(
    facts: &Facts,
    apple_keyboard: Option<&'static str>,
    keyboards: Vec<FoundKeyboard>,
    computer: Computer,
) -> Snapshot {
    let power = power(facts);
    Snapshot {
        power,
        working: matches!(&facts.engine, Some((Mode::Active, _))),
        rival: matches!(power, Power::Steps { rival: true, .. }),
        apple_keyboard,
        keyboards,
        computer,
    }
}

pub struct Linux {
    root: ConfigRoot,
    behind: Behind,
    recording: Option<Recording>,
    watch: Option<Receiver<Front>>,
}

impl Linux {
    pub fn new(root: ConfigRoot, wake: impl Fn() + Send + Sync + 'static) -> Linux {
        let mut bus = None;
        let look = move |wanted: &Wanted| {
            bus = bus.take().or_else(|| bus::session().ok());
            let facts = match &bus {
                Some(bus) => setup::read_facts(bus, wanted),
                None => Facts::nothing(wanted),
            };
            let choice = bus.as_ref().map(|b| Engine(b.clone()).keyboards()).unwrap_or_default();
            let (name, note) = setup::computer(bus.as_ref());
            snapshot(&facts, keyboards::apple(), choice, Computer { name, note })
        };
        let wake: Wake = std::sync::Arc::new(wake);
        Linux { root, behind: Behind::start(wake, look), recording: None, watch: None }
    }
}

fn front(app: App) -> Front {
    let exe = app.facts().exe_name.to_string();
    Front {
        name: if app.name.is_empty() { app.class.clone() } else { app.name },
        exe,
        class: app.class,
        ..Front::default()
    }
}

fn run(program: &str, args: &[&str]) -> Result<(), String> {
    Command::new(program).args(args).spawn().map(drop).map_err(|e| format!("{program}: {e}"))
}

impl Host for Linux {
    fn snapshot(&self) -> Option<Snapshot> {
        self.behind.snapshot()
    }

    fn set_wanted(&mut self, wanted: &Wanted) {
        self.behind.set_wanted(wanted);
    }

    fn turn_on(&mut self) {
        let root = self.root.clone();
        self.behind.run(move || {
            configio::ensure_starter(&root, builtin::starter(Os::Linux))?;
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

    /// Nobody can tell which program it is, let alone where it is turned off.
    fn open_rival(&mut self) -> Result<(), String> {
        let names = keyboards::rivals();
        Err(match names.as_slice() {
            [] => "Another program has taken the keyboard. Stop it, then try again.".into(),
            names => {
                format!("This program has taken the keyboard: {}. Stop it, then try again.", names.join(", "))
            }
        })
    }

    fn restart(&mut self) -> Result<(), String> {
        // The desktop asks again if a program has unsaved work.
        run("gnome-session-quit", &["--logout", "--no-prompt"])
    }

    fn open_in_editor(&mut self, file: &Path) {
        let _ = run("xdg-open", &[&file.to_string_lossy()]);
    }

    fn open_page(&mut self, page: &str) -> Result<(), String> {
        run("xdg-open", &[page])
    }

    fn open_apps(&mut self) -> Vec<Front> {
        let me = std::process::id();
        let apps = bus::session().map(|b| Shell(b).apps()).unwrap_or_default();
        apps.into_iter().filter(|a| a.pid != me && !a.class.is_empty()).map(front).collect()
    }

    fn record(&mut self, keyboard: &KeyboardProfile) -> Result<(), String> {
        self.recording = None;
        let (facts, none) = (HostFacts::on(Os::Linux), AdvisoryFacts::default());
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
        self.watch = Some(seen);
        let wake = self.behind.wake.clone();
        // Ends when nobody listens any more.
        std::thread::spawn(move || {
            let me = std::process::id();
            let conn = bus::session()?;
            let desktop = Shell(conn.clone());
            shell::watch(conn, move |news| {
                let shell::News::Front(Some(app)) = news else { return };
                if app.pid == me || app.class.is_empty() {
                    return;
                }
                match tell.send(front(app)) {
                    Ok(()) => desktop.raise(me),
                    Err(_) => drop(desktop.0.clone().close()),
                }
                wake();
            })
        });
    }

    fn front(&mut self) -> Option<Front> {
        self.watch.as_ref()?.try_iter().last()
    }

    fn stop_watching(&mut self) {
        self.watch = None;
    }
}
