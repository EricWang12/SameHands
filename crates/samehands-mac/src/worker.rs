//! The engine program: puts the tap in the way of the keys as long as the user allows it, and tells it which
//! app is in front and what the settings say.

use crate::event::Raw;
use crate::hands::Hands;
use crate::status::{Teller, is_recording, state};
use crate::sys::{self, App, Ears, Tap, now_ms};
use crate::translate::Out;
use crate::{paths, setup};
use samehands_config::{AdvisoryFacts, HostFacts};
use samehands_core::binding::{Call, SameHandsOp};
use samehands_core::{EngineConfig, EngineEvent, Os};
use samehands_host::configio::{self, ConfigRoot, LastGood};
use samehands_host::switch::Mode;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Default)]
pub struct Options {
    pub config_dir: Option<PathBuf>,
    /// End by itself after this time, whatever happens: for the first tries.
    pub limit: Option<Duration>,
    /// For tests: what other programs type counts as well, as if it came from a keyboard.
    pub any_source: bool,
}

/// The settings, and whether their files have changed.
struct Settings {
    root: ConfigRoot,
    last_good: LastGood,
    generation: u32,
    seen: u64,
    /// Some editors save in several steps, so a change waits until it was there twice.
    changing: bool,
}

impl Settings {
    fn new(root: ConfigRoot) -> Settings {
        let last_good = LastGood::new(Some(paths::state_dir().join("last-good")));
        Settings { root, last_good, generation: 0, seen: 0, changing: false }
    }

    fn have_changed(&mut self) -> bool {
        let now = configio::fingerprint(&configio::files(&self.root));
        let is_new = std::mem::replace(&mut self.seen, now) != now;
        std::mem::replace(&mut self.changing, is_new) && !is_new
    }

    /// The settings that count now, and the first thing that is wrong with the user's.
    fn read(&mut self) -> (Arc<EngineConfig>, Option<String>) {
        self.generation += 1;
        self.seen = configio::fingerprint(&configio::files(&self.root));
        self.changing = false;
        let (facts, none) = (HostFacts::on(Os::Macos), AdvisoryFacts::default());
        let (read, n) = (configio::read_plain, self.generation);
        let loaded =
            configio::load_and_compile(&self.root, read, &facts, &none, n, false, Some(&mut self.last_good));
        let error = loaded.first_config_error().map(|e| e.to_string());
        eprintln!("settings {n} read: {} error(s)", loaded.error_count());
        (loaded.output.config.clone(), error)
    }
}

struct Program {
    teller: Teller,
    told: (Mode, &'static str),
    settings: Settings,
    error: Option<String>,
    hands: Hands,
    tap: Option<Tap>,
    allowed: bool,
    front: App,
    /// The app that came to the front since the last look.
    news: Rc<Cell<Option<App>>>,
    /// The app that was there at the last look.
    looked: App,
    shown: Vec<Arc<str>>,
    any_source: bool,
    end_ms: Option<u64>,
}

impl Program {
    /// What has to be known before the next key.
    fn catch_up(&mut self) -> Vec<Out> {
        let mut out = match self.news.take() {
            Some(app) if app != self.front => {
                let out = self.hands.front(&app.id);
                self.front = app;
                out
            }
            _ => vec![],
        };
        // The window is an app without a name when it was not started from its bundle.
        let ours = self.front.id == setup::BUNDLE || self.front.id.is_empty();
        out.extend(self.hands.record(ours && is_recording(&paths::state_dir())));
        out
    }

    /// Do what is not for the keyboard, and give back the rest.
    fn follow(&mut self, all: Vec<Out>) -> Vec<Out> {
        let (mut keys, mut todo) = (vec![], VecDeque::from(all));
        while let Some(o) = todo.pop_front() {
            match o {
                Out::Call(Call::SameHands(op)) => todo.extend(self.own(op)),
                Out::Call(_) => {}
                Out::Notice(text) if self.shown.contains(&text) => {}
                Out::Notice(text) => {
                    notify("Same Hands", &text);
                    self.shown.push(text);
                }
                o => keys.push(o),
            }
        }
        while let Some(e) = self.hands.next_event() {
            if e == EngineEvent::PanicReset {
                notify("Same Hands", "Keyboard reset. Press the panic chord again within 3 s to pause.");
            }
        }
        if let Some(t) = self.hands.until() {
            sys::again_in(t.saturating_sub(now_ms()));
        }
        keys
    }

    fn own(&mut self, op: SameHandsOp) -> Vec<Out> {
        match op {
            SameHandsOp::PauseToggle => self.hands.pause(),
            SameHandsOp::ResetKeyboard => self.hands.let_go(),
            SameHandsOp::Reload => self.read_settings(),
            SameHandsOp::ShowStatus => {
                let (mode, place) = (self.told.0.name(), self.hands.place());
                notify("Same Hands", &format!("{mode}\nIn front: {place}"));
                vec![]
            }
        }
    }

    fn read_settings(&mut self) -> Vec<Out> {
        let (cfg, error) = self.settings.read();
        if let Some(e) = &error {
            eprintln!("config error: {e}");
            if self.error.is_none() {
                let more = "The last good configuration stays active. Run `samehands check` for details.";
                notify("Same Hands: configuration error", more);
            }
        }
        self.error = error;
        self.hands.settings(cfg)
    }

    /// Put the tap up as soon as it is allowed, and take it away as soon as it is not: a Mac can hang with
    /// one that stays.
    fn see_to_the_tap(&mut self, me: &'static RefCell<Program>) -> Vec<Out> {
        self.allowed = sys::is_allowed(false);
        match &self.tap {
            None if self.allowed => self.tap = Tap::new(me),
            Some(_) if !self.allowed => {
                self.tap = None;
                return self.hands.let_go();
            }
            Some(tap) if !tap.is_on() => tap.turn_on(),
            _ => {}
        }
        vec![]
    }

    /// The Mac tells of every app that comes to the front. This is for the case that it does not.
    fn look_at_the_front(&mut self) {
        let now = sys::front();
        if std::mem::replace(&mut self.looked, now.clone()) == now && now != self.front {
            self.news.set(Some(now));
        }
    }

    fn tell(&mut self) {
        let now = state(self.allowed, self.tap.as_ref().is_some_and(Tap::is_on), self.hands.mode());
        if now == self.told {
            return;
        }
        self.told = now;
        eprintln!("{} {}", now.0.name(), now.1);
        if let Err(e) = self.teller.tell(now.0, now.1) {
            eprintln!("the window does not hear of it: {e}");
        }
    }
}

impl Ears for Program {
    /// What other programs type is what they mean.
    fn is_key(&self, mark: i64, sender: i64) -> bool {
        mark != sys::OURS && (sender == 0 || self.any_source)
    }

    fn key(&mut self, raw: &Raw) -> Vec<Out> {
        let mut out = self.catch_up();
        out.extend(self.hands.key(raw, now_ms()));
        self.follow(out)
    }

    fn mouse(&mut self, flags: u64) -> u64 {
        self.hands.mouse(flags)
    }

    fn tap_is_off(&mut self) {
        eprintln!("the Mac turned the tap off");
        if let Some(tap) = &self.tap {
            tap.turn_on();
        }
    }

    fn tick(&mut self, me: &'static RefCell<Program>) {
        let end = sys::shall_end() || self.end_ms.is_some_and(|t| now_ms() >= t);
        let mut out = if end { self.hands.let_go() } else { self.see_to_the_tap(me) };
        if !end {
            self.look_at_the_front();
            out.extend(self.catch_up());
            if self.settings.have_changed() {
                out.extend(self.read_settings());
            }
            out.extend(self.hands.time(now_ms()));
        }
        let out = self.follow(out);
        sys::post(&out);
        if end {
            self.tap = None;
            sys::stop();
        } else {
            self.tell();
        }
    }
}

/// Say it at the edge of the screen.
fn notify(title: &str, text: &str) {
    const SCRIPT: &str = "on run argv\n\
                          display notification (item 2 of argv) with title (item 1 of argv)\n\
                          end run";
    let (title, text) = (title.to_string(), text.to_string());
    // It takes a moment, and the keys must not wait for it.
    std::thread::spawn(move || Command::new("osascript").args(["-e", SCRIPT, &title, &text]).output());
}

/// Run until the user or the Mac ends it. The result is the exit code of the process; 0 = do not start it
/// again.
pub fn run(options: Options) -> i32 {
    match start(options) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("samehandsd: {e}");
            2
        }
    }
}

fn start(options: Options) -> std::io::Result<()> {
    eprintln!("samehandsd {}", samehands_core::VERSION);
    let Some(teller) = Teller::new(&paths::state_dir())? else {
        eprintln!("another one is running");
        return Ok(());
    };
    sys::end_on_request();
    let mut settings = Settings::new(paths::config_root(options.config_dir));
    let (cfg, error) = settings.read();
    if let Some(e) = &error {
        eprintln!("config error: {e}");
    }
    let news = Rc::new(Cell::new(Some(sys::front())));
    let hear = news.clone();
    let _watch = sys::watch_front(move |app| hear.set(Some(app)));
    let program = Program {
        teller,
        told: (Mode::Inactive, "start"),
        settings,
        error,
        hands: Hands::new(cfg),
        tap: None,
        // The Mac shows the user where to allow it.
        allowed: sys::is_allowed(true),
        front: App::default(),
        news,
        looked: App::default(),
        shown: vec![],
        any_source: options.any_source,
        end_ms: options.limit.map(|l| now_ms() + l.as_millis() as u64),
    };
    // It lives as long as the process, and so does what the Mac keeps of it.
    sys::run(Box::leak(Box::new(RefCell::new(program))));
    eprintln!("the end");
    Ok(())
}
