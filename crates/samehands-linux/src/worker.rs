//! The engine program: starts the threads, knows what the desktop and the login session say, and decides
//! with it whether the keyboards are ours.

use crate::actions::{self, Actions, notify};
use crate::choice::Known;
use crate::keyboards::{self, Plugged};
use crate::login::{self, Console};
use crate::reader::{self, Cmd, Count, News, Shared};
use crate::service::{Service, Status};
use crate::setup::Extension;
use crate::shell::{self, App, Shell};
use crate::sys::{BUS_I8042, Rights, now_ms};
use crate::tray::{self, Icon, Look};
use crate::typist::{Told, Typist};
use crate::{bus, log_error, log_info, log_warn, paths, setup};
use samehands_config::{AdvisoryFacts, HostFacts};
use samehands_core::binding::{Call, SameHandsOp};
use samehands_core::context::ContextView;
use samehands_core::engine::pause;
use samehands_core::keymap::ContextMode;
use samehands_core::{Control, Convention, EngineConfig, EngineEvent, Os, RunMode};
use samehands_host::configio::{self, ConfigRoot, LastGood};
use samehands_host::icon::{Badge, IconState};
use samehands_host::switch::Mode;
use samehands_host::watchdog::Silence;
use std::collections::{BTreeSet, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::fdo::{RequestNameFlags, RequestNameReply};

/// Between two looks at the thread that has the keyboards.
const LOOK: Duration = Duration::from_millis(500);
/// So many looks without an answer (5 s): it hangs.
const SILENT: u32 = 10;
/// Between two looks at the settings files.
const POLL: Duration = Duration::from_millis(500);

#[derive(Clone, Default)]
pub struct Options {
    pub config_dir: Option<PathBuf>,
    pub reader: reader::Options,
}

enum Event {
    Config(Arc<EngineConfig>, Report),
    Reader(News),
    Notice(Arc<str>),
    Op(SameHandsOp),
    Shell(shell::News),
    Login(login::News),
    Tray(tray::Cmd),
}

/// How reading the settings went.
#[derive(Clone, Debug)]
struct Report {
    first_error: Option<String>,
    habits: Convention,
    /// The keyboards that are left alone, in small letters.
    left_out: BTreeSet<String>,
}

fn read_settings(
    root: &ConfigRoot,
    generation: u32,
    last_good: &mut LastGood,
) -> (Arc<EngineConfig>, Report) {
    let (facts, advisory) = (HostFacts::on(Os::Linux), AdvisoryFacts::default());
    let read = configio::read_plain;
    let loaded =
        configio::load_and_compile(root, read, &facts, &advisory, generation, false, Some(last_good));
    let first_error = loaded
        .first_config_error()
        .map(|d| format!("{}:{}:{} {} {}", d.file, d.line, d.col, d.code, d.message));
    log_info!("settings {generation} read: {} error(s)", loaded.error_count());
    let left_out = loaded.output.left_out.iter().map(|id| id.to_ascii_lowercase()).collect();
    (loaded.output.config.clone(), Report { first_error, habits: loaded.output.habits, left_out })
}

/// Read the settings again when their files change, or when asked to.
fn watch_settings(
    root: ConfigRoot,
    mut last_good: LastGood,
    asked: Receiver<()>,
    events: Sender<Event>,
) -> io::Result<()> {
    let watch = move || {
        let files = configio::files(&root);
        let (mut seen, mut generation) = (configio::fingerprint(&files), 1);
        loop {
            let ask = match asked.recv_timeout(POLL) {
                Ok(()) => true,
                Err(RecvTimeoutError::Timeout) => false,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if !ask && configio::fingerprint(&files) == seen {
                continue;
            }
            // Some editors save in several steps.
            std::thread::sleep(Duration::from_millis(150));
            seen = configio::fingerprint(&files);
            generation += 1;
            let (cfg, report) = read_settings(&root, generation, &mut last_good);
            let _ = events.send(Event::Config(cfg, report));
        }
    };
    std::thread::Builder::new().name("ku-config".into()).spawn(watch).map(drop)
}

/// What decides how the engine is.
#[derive(Clone, Copy, Debug)]
struct Facts {
    mode: RunMode,
    keyboards: Count,
    /// The extension in the desktop answers.
    shell: bool,
    /// The desktop is GNOME.
    gnome: bool,
    /// Where the user's desktop is on the screen, if it is.
    screen: Option<Console>,
}

/// How the engine is, and what is missing, if something is.
fn state(f: &Facts) -> (Mode, &'static str) {
    match f {
        Facts { gnome: false, shell: false, .. } => (Mode::Inactive, "desktop"),
        Facts { shell: false, .. } => (Mode::Inactive, "shell"),
        Facts { screen: None, .. } => (Mode::Inactive, "session"),
        Facts { keyboards: Count { refused: true, .. }, .. } => (Mode::Inactive, "rights"),
        Facts { keyboards: Count { busy: true, taken: 0, .. }, .. } => (Mode::Shadow, "keyboard"),
        Facts { keyboards: Count { found: 1.., taken: 0, .. }, .. } => (Mode::Inactive, "start"),
        Facts { mode: RunMode::Active, .. } => (Mode::Active, ""),
        Facts { mode: RunMode::Shadow, .. } => (Mode::Shadow, ""),
        Facts { mode: RunMode::Paused(_), .. } => (Mode::Paused, ""),
    }
}

/// The same in words. `new`: the desktop does not know the extension yet.
fn mode_text(state: (Mode, &str), new: bool) -> &'static str {
    match state {
        (Mode::Active, _) => "Active",
        (Mode::Paused, _) => "Paused",
        (Mode::Shadow, _) => "Another program has the keyboard",
        (Mode::Inactive, "desktop") => "This desktop is not supported",
        (Mode::Inactive, "shell") if new => "Log out and in once",
        (Mode::Inactive, "shell") => "The GNOME extension is off",
        (Mode::Inactive, "rights") => "No access to the keyboard",
        (Mode::Inactive, "start") => "Starting",
        (Mode::Inactive, _) => "Inactive",
    }
}

struct Program {
    bus: Connection,
    shared: Arc<Shared>,
    status: Arc<Status>,
    reload: Sender<()>,
    events: Sender<Event>,
    icon: Option<Icon>,
    shell: Shell,
    cfg: Arc<EngineConfig>,
    report: Report,
    plugged: Vec<Plugged>,
    /// The keyboards that the user knows of.
    known: Known,
    /// The app in front.
    front: App,
    facts: Facts,
    /// The desktop does not know our extension yet: it looks for new ones when the user logs in.
    new: bool,
    /// The settings want nothing to do with the app in front.
    off: bool,
    context: String,
    paused: bool,
    pause_until: Option<u64>,
    shown: HashSet<String>,
}

impl Program {
    fn control(&self, c: Control) {
        self.shared.send(Cmd::Control(c));
    }

    fn state(&self) -> (Mode, &'static str) {
        state(&self.facts)
    }

    fn look(&self) -> Look {
        let mode = mode_text(self.state(), self.new).to_string();
        let whose = if self.report.habits == Convention::Win { "Windows" } else { "Mac" };
        let error = if self.report.first_error.is_some() { " · config error" } else { "" };
        Look {
            state: match self.state().0 {
                Mode::Active => IconState::Active,
                Mode::Shadow => IconState::Shadow,
                Mode::Paused => IconState::Paused,
                Mode::Inactive => IconState::Inactive,
            },
            badge: if self.report.first_error.is_some() { Badge::Error } else { Badge::None },
            tooltip: format!("Same Hands · {mode} · {whose} shortcuts{error}"),
            mode,
            context: self.context.clone(),
            paused: self.paused,
        }
    }

    /// Something changed: say so to whoever shows it.
    fn refresh(&mut self) {
        let (mode, why) = self.state();
        if self.status.get() != (mode, why) {
            log_info!("{} {why}", mode.name());
        }
        self.status.set(mode, why);
        let look = self.look();
        match &self.icon {
            Some(icon) => icon.set(look),
            None => {
                let events = self.events.clone();
                self.icon = Icon::show(look, move |c| drop(events.send(Event::Tray(c))));
            }
        }
    }

    /// Put the rules for the app in front into force. `moved`: it is another app, so nothing stays down
    /// for the old one.
    fn place(&mut self, moved: bool) {
        let (id, mode, flags, label) = self.cfg.resolver.resolve(&self.front.facts());
        let view = ContextView { id, flags, generation: self.cfg.generation };
        self.shared.context.store(view.pack(), Ordering::Release);
        self.context = if id == 0 { "global" } else { label }.to_string();
        self.off = mode == ContextMode::Off;
        if moved {
            self.control(Control::FocusChanged);
        }
        self.take();
    }

    fn take(&self) {
        self.shared.send(Cmd::Take(self.facts.shell && self.facts.screen.is_some() && !self.off));
    }

    /// Which keyboards the window offers. The settings or the keyboards have changed.
    fn choose(&mut self) {
        self.status.set_keyboards(self.known.choice(&self.plugged, &self.report.left_out));
    }

    fn once(&mut self, title: &str, text: &str) {
        if self.shown.insert(text.into()) {
            notify(&self.bus, title, text);
        }
    }

    fn pause(&mut self, paused: bool, minutes: Option<u64>) {
        self.paused = paused;
        self.pause_until = minutes.map(|m| now_ms() + m * 60_000);
        let mode = if paused { RunMode::Paused(pause::USER) } else { RunMode::Active };
        self.control(Control::SetRunMode(mode));
    }

    fn open_window(&self) {
        if !self.shell.open(&["samehands.desktop"]) {
            notify(&self.bus, "The Same Hands window did not open", "samehands.desktop is missing.");
        }
    }

    fn own(&mut self, op: SameHandsOp) {
        match op {
            SameHandsOp::PauseToggle => self.pause(!self.paused, None),
            SameHandsOp::Reload => drop(self.reload.send(())),
            SameHandsOp::ResetKeyboard => self.shared.send(Cmd::LetGo),
            SameHandsOp::ShowStatus => {
                let text = format!("{}\nIn front: {}", mode_text(self.state(), self.new), self.context);
                notify(&self.bus, "Same Hands", &text);
            }
        }
    }

    /// `false` = quit.
    fn event(&mut self, event: Event) -> bool {
        match event {
            Event::Config(cfg, report) => {
                if let Some(e) = &report.first_error {
                    log_warn!("config error: {e}");
                    if self.report.first_error.is_none() {
                        notify(
                            &self.bus,
                            "Same Hands: configuration error",
                            "The last good configuration stays active. Run `samehands check` for details.",
                        );
                    }
                }
                (self.cfg, self.report) = (cfg.clone(), report);
                self.control(Control::SetConfig(cfg));
                self.shared.send(Cmd::LeaveOut(self.report.left_out.clone()));
                self.choose();
                self.place(false);
            }
            Event::Reader(News::Mode(mode)) => {
                self.facts.mode = mode;
                // Both Shift keys and Esc pause and resume without the menu.
                self.paused = matches!(mode, RunMode::Paused(r) if r & pause::USER != 0);
                if !self.paused {
                    self.pause_until = None;
                }
            }
            Event::Reader(News::Keyboards(count)) => self.facts.keyboards = count,
            Event::Reader(News::Plugged(all)) => {
                self.plugged = all;
                self.choose();
            }
            Event::Reader(News::Engine(e)) => match e {
                EngineEvent::PanicReset => notify(
                    &self.bus,
                    "Same Hands",
                    "Keyboard reset. Press the panic chord again within 3 s to pause.",
                ),
                EngineEvent::Overflow => log_warn!("too much at once: every key was released"),
                EngineEvent::ModeChanged(_)
                | EngineEvent::BelowHookDemoted { .. }
                | EngineEvent::ConfigApplied { .. }
                | EngineEvent::UnmappedChord { .. } => {}
            },
            Event::Notice(text) => self.once("Same Hands", &text),
            Event::Op(op) => self.own(op),
            Event::Shell(shell::News::Front(app)) => {
                self.facts.shell = app.is_some();
                if app.is_none() {
                    self.new = setup::extension(&self.bus) == Extension::New;
                    if setup::extensions_are_off(&self.bus) {
                        self.once(
                            "Your shortcuts are off",
                            "GNOME turned its extensions off. Open Same Hands to start again.",
                        );
                    }
                }
                self.front = app.unwrap_or_default();
                self.place(true);
            }
            Event::Shell(shell::News::Keyboard(repeat)) => self.shared.send(Cmd::Repeat(repeat)),
            Event::Login(login::News::Screen(screen)) => {
                self.facts.screen = screen;
                self.shared.console.store(screen.unwrap_or(0), Ordering::Release);
                self.take();
            }
            Event::Login(login::News::Sleep) => self.control(Control::HardRelease),
            Event::Tray(cmd) => match cmd {
                tray::Cmd::Open => self.open_window(),
                tray::Cmd::TogglePause => self.own(SameHandsOp::PauseToggle),
                tray::Cmd::PauseFor15Minutes => self.pause(true, Some(15)),
                tray::Cmd::Reset => self.own(SameHandsOp::ResetKeyboard),
                tray::Cmd::Reload => self.own(SameHandsOp::Reload),
                tray::Cmd::Quit => return false,
            },
        }
        self.refresh();
        true
    }

    fn run(&mut self, events: &Receiver<Event>) {
        let mut silence = Silence::default();
        let mut next = now_ms();
        loop {
            let go_on = match events.recv_timeout(LOOK) {
                Ok(e) => self.event(e),
                Err(e) => e == RecvTimeoutError::Timeout,
            };
            if !go_on {
                return;
            }
            let now = now_ms();
            if now < next {
                continue;
            }
            next = now + LOOK.as_millis() as u64;
            if self.pause_until.is_some_and(|t| now >= t) {
                self.pause(false, None);
            }
            if silence.look(self.shared.pong.load(Ordering::Acquire)) >= SILENT {
                log_error!("the thread that has the keyboards does not answer");
                std::process::exit(3);
            }
            self.shared.send(Cmd::Ping(now));
        }
    }
}

/// What the desktop says is for the loop. Only who is in front counts at once, whatever the loop is waiting
/// for: keys that are recorded are for that window alone.
fn hear(status: Arc<Status>, events: Sender<Event>) -> impl FnMut(shell::News) {
    move |news| {
        if let shell::News::Front(app) = &news {
            status.front.store(app.as_ref().map_or(0, |a| a.pid), Ordering::Release);
        }
        let _ = events.send(Event::Shell(news));
    }
}

/// Threads that listen to a bus. If one ends, the bus is gone, and with it the desktop.
fn listen(name: &str, watch: impl FnOnce() -> zbus::Result<()> + Send + 'static) -> io::Result<()> {
    let what = name.to_string();
    let run = move || match watch() {
        Ok(()) => log_warn!("{what}: the bus is gone"),
        Err(e) => log_warn!("{what}: {e}"),
    };
    std::thread::Builder::new().name(name.into()).spawn(run).map(drop)
}

/// Run until the user quits. The result is the exit code of the process; 0 = do not start it again. This
/// has to be the first thing that the program does.
pub fn run(options: Options) -> i32 {
    let rights = Rights::put_away().inspect(|r| {
        if r.has_any() {
            // SAFETY: there is no other thread yet.
            unsafe { std::env::set_var("DBUS_SESSION_BUS_ADDRESS", bus::standard_address()) };
        }
    });
    match rights.map_err(Into::into).and_then(|r| start(options, r)) {
        Ok(()) => 0,
        Err(e) => {
            log_error!("{e}");
            2
        }
    }
}

fn start(options: Options, rights: Rights) -> Result<(), Box<dyn std::error::Error>> {
    log_info!("samehandsd {}", samehands_core::VERSION);
    let bus = bus::session()?;
    let (shared, status) = (Shared::new(login::console_on_the_screen)?, Status::new());
    let service = Service { status: status.clone(), reader: shared.clone(), recording: Mutex::new(None) };
    // Before anybody can find us by our name: a question that comes too early never gets an answer.
    bus.object_server().at(bus::ENGINE_PATH, service)?;
    if !is_the_only_one(&bus)? {
        log_info!("another one is running");
        return Ok(());
    }
    let root = paths::config_root(options.config_dir);
    let mut last_good = LastGood::new(Some(paths::state_dir().join("last-good")));
    let (cfg, report) = read_settings(&root, 1, &mut last_good);

    let (events, inbox) = channel();
    let (work, todo) = channel();
    let (calls, called) = channel::<Call>();
    let (reload, reloads) = channel();

    let internal = keyboards::devices()
        .iter()
        .filter_map(|d| keyboards::Keyboard::open(d, &rights, false).ok().flatten())
        .any(|k| k.id.bus == BUS_I8042);
    let typist = Typist::new(shared.clone(), rights, internal)
        .map_err(|e| format!("no keyboard of our own (/dev/uinput): {e}"))?;
    // The first thing that it hears, so it never reads one of them.
    shared.send(Cmd::LeaveOut(report.left_out.clone()));
    let tell = events.clone();
    reader::start(shared.clone(), cfg.clone(), rights, &typist, work.clone(), options.reader, move |n| {
        let _ = tell.send(Event::Reader(n));
    })?;
    let tell = events.clone();
    typist.start(todo, move |t| {
        let _ = match t {
            Told::Call(c) => calls.send(c).map_err(drop),
            Told::Notice(n) => tell.send(Event::Notice(n)).map_err(drop),
        };
    })?;

    let shell = Shell(bus::session()?);
    let tell = events.clone();
    let hands = Actions { shell: shell.clone(), login: actions::login(), shared: shared.clone(), work };
    hands.start(called, move |op| drop(tell.send(Event::Op(op))))?;
    watch_settings(root, last_good, reloads, events.clone())?;
    let hears = hear(status.clone(), events.clone());
    listen("ku-shell", move || shell::watch(bus::session()?, hears))?;
    let tell = events.clone();
    let follow = move || login::follow(bus::system, move |n| drop(tell.send(Event::Login(n))));
    std::thread::Builder::new().name("ku-login".into()).spawn(follow)?;

    let facts = Facts {
        mode: RunMode::Active,
        keyboards: Count::default(),
        shell: false,
        gnome: setup::is_gnome(&bus),
        screen: None,
    };
    let mut program = Program {
        bus,
        shared: shared.clone(),
        status,
        reload,
        events,
        icon: None,
        shell,
        cfg,
        report: report.clone(),
        plugged: Vec::new(),
        known: Known::new(paths::state_dir().join("keyboards")),
        front: App::default(),
        facts,
        new: false,
        off: false,
        context: "global".into(),
        paused: false,
        pause_until: None,
        shown: HashSet::new(),
    };
    if let Some(e) = &report.first_error {
        log_warn!("config error: {e}");
    }
    program.run(&inbox);
    log_info!("the end");
    Ok(())
}

/// Two engines would take the keys from each other.
fn is_the_only_one(bus: &Connection) -> zbus::Result<bool> {
    match bus.request_name_with_flags(bus::ENGINE, RequestNameFlags::DoNotQueue.into()) {
        Ok(reply) => Ok(reply == RequestNameReply::PrimaryOwner || reply == RequestNameReply::AlreadyOwner),
        Err(zbus::Error::NameTaken) => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_say_which_keyboards_are_left_alone() {
        let dir = std::env::temp_dir().join(format!("samehands-left-out-{}", std::process::id()));
        let root = paths::config_root(Some(dir.clone()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = "version = 1\n[device.\"05AC:024F\"]\nenabled = false\n[device.\"1:2\"]\nenabled = true\n";
        std::fs::write(dir.join("samehands.toml"), text).unwrap();
        let (_, report) = read_settings(&root, 1, &mut LastGood::new(None));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(report.first_error, None);
        assert_eq!(report.left_out, BTreeSet::from(["05ac:024f".to_string()]));
    }

    #[test]
    fn who_is_in_front_is_known_before_the_loop_gets_to_it() {
        let (status, (events, inbox)) = (Status::new(), channel());
        let mut hears = hear(status.clone(), events);
        let front = || status.front.load(Ordering::Acquire);
        hears(shell::News::Front(Some(App { pid: 7, ..App::default() })));
        assert_eq!(front(), 7);
        hears(shell::News::Keyboard([500, 30]));
        assert_eq!(front(), 7);
        hears(shell::News::Front(None));
        assert_eq!(front(), 0);
        assert_eq!(inbox.try_iter().count(), 3, "the loop hears it all as well");
    }

    #[test]
    fn the_menu_says_what_is_the_matter_with_the_extension() {
        let missing = (Mode::Inactive, "shell");
        assert_eq!(mode_text(missing, true), "Log out and in once");
        assert_eq!(mode_text(missing, false), "The GNOME extension is off");
        assert_eq!(mode_text((Mode::Active, ""), false), "Active");
    }

    #[test]
    fn what_is_missing_comes_first() {
        let good = Facts {
            mode: RunMode::Active,
            keyboards: Count { found: 1, taken: 1, busy: false, refused: false },
            shell: true,
            gnome: true,
            screen: Some(2),
        };
        assert_eq!(state(&good), (Mode::Active, ""));
        assert_eq!(state(&Facts { mode: RunMode::Paused(pause::USER), ..good }), (Mode::Paused, ""));
        assert_eq!(state(&Facts { shell: false, ..good }), (Mode::Inactive, "shell"));
        assert_eq!(state(&Facts { shell: false, gnome: false, ..good }), (Mode::Inactive, "desktop"));
        // Another desktop could have an extension of its own.
        assert_eq!(state(&Facts { gnome: false, ..good }), (Mode::Active, ""));
        assert_eq!(state(&Facts { screen: None, ..good }), (Mode::Inactive, "session"));
        let refused = Count { refused: true, ..Count::default() };
        assert_eq!(state(&Facts { keyboards: refused, ..good }), (Mode::Inactive, "rights"));
        let busy = Count { found: 2, taken: 0, busy: true, refused: false };
        assert_eq!(state(&Facts { keyboards: busy, ..good }), (Mode::Shadow, "keyboard"));
        // One of two is enough to work.
        let one = Count { taken: 1, ..busy };
        assert_eq!(state(&Facts { keyboards: one, ..good }), (Mode::Active, ""));
        // The first moment, until they are ours: nothing works yet.
        let not_yet = Count { found: 2, ..Count::default() };
        assert_eq!(state(&Facts { keyboards: not_yet, ..good }), (Mode::Inactive, "start"));
        // A keyboard may be plugged in later.
        assert_eq!(state(&Facts { keyboards: Count::default(), ..good }), (Mode::Active, ""));
    }
}
