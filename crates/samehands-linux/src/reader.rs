//! The thread that has the keyboards. It takes them when it is told to, gives their keys to the engine,
//! and lets them go again. If it ends for any reason, the kernel lets them go.

use crate::keyboards::{self, Change, Changes, Keyboard, Kind, Plugged};
use crate::login::Console;
use crate::sys::{self, Event, Id, Repeat, Rights, kind, now_ms, now_us};
use crate::translate::{Translator, Work};
use crate::typist::{self, Typist};
use rustix::event::{EventfdFlags, PollFd, PollFlags, Timespec, eventfd, poll};
use rustix::fd::{AsFd, OwnedFd};
use samehands_core::context::ContextView;
use samehands_core::{Control, EngineConfig, EngineEvent, RunMode};
use std::collections::{BTreeSet, VecDeque};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

/// How often to try again to take a keyboard.
const RETRY_MS: u64 = 1000;
/// How often the engine looks at its clock while something is held.
const TICK_MS: u64 = 250;
/// Keys that waited this long to be read are nobody's any more: we were stopped, and it is not known who
/// typed them. An engine that hangs for so long is started again anyway.
const TOO_LATE_US: u64 = 5_000_000;

pub enum Cmd {
    Control(Control),
    /// Whether the keyboards are ours, while our console is on the screen.
    Take(bool),
    /// These are never ours: the user wants them as if we were not there.
    LeaveOut(BTreeSet<String>),
    /// The user wants every key up. Unlike everything else that lets go of the keys, this one types: the
    /// user is there, so it wakes no screen.
    LetGo,
    Repeat(Repeat),
    Record(Recording),
    /// Answer by setting [`Shared::pong`].
    Ping(u64),
    End,
}

/// From now on keys (and whether they came up) go there and nowhere else, while somebody listens there.
pub struct Recording {
    pub to: Sender<(u16, bool)>,
    /// Asked for each key: the window that they are for can lose its place in front at any time.
    pub goes_on: Box<dyn Fn() -> bool + Send>,
}

/// The keyboards, in numbers.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct Count {
    pub found: usize,
    pub taken: usize,
    /// Another program has one.
    pub busy: bool,
    /// We may not open one.
    pub refused: bool,
}

pub enum News {
    Engine(EngineEvent),
    Mode(RunMode),
    Keyboards(Count),
    /// All that are plugged in, also those that are left out.
    Plugged(Vec<Plugged>),
}

/// What other threads tell this one.
pub struct Shared {
    /// The app in front, as a packed [`ContextView`].
    pub context: AtomicU64,
    /// The lights that are on, one bit for each.
    pub lights: AtomicU64,
    pub pong: AtomicU64,
    /// The console of our desktop; 0 = none.
    pub console: AtomicU32,
    /// Asks which one is on the screen.
    screen: fn() -> Option<Console>,
    cmds: Mutex<VecDeque<Cmd>>,
    wake: OwnedFd,
}

impl Shared {
    /// `screen`: which console is on the screen (from the kernel, except in tests).
    pub fn new(screen: fn() -> Option<Console>) -> io::Result<Arc<Shared>> {
        Ok(Arc::new(Shared {
            context: AtomicU64::new(0),
            lights: AtomicU64::new(0),
            pong: AtomicU64::new(now_ms()),
            console: AtomicU32::new(0),
            screen,
            cmds: Mutex::default(),
            wake: eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)?,
        }))
    }

    pub fn send(&self, cmd: Cmd) {
        self.cmds.lock().unwrap_or_else(PoisonError::into_inner).push_back(cmd);
        let _ = rustix::io::write(&self.wake, &1u64.to_ne_bytes());
    }

    fn commands(&self) -> VecDeque<Cmd> {
        let _ = rustix::io::read(&self.wake, &mut [0; 8]);
        std::mem::take(&mut self.cmds.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Whether our desktop is on the screen: else the keys that are typed are somebody else's, and so would
    /// be those that we type. Whoever has the keys in hand asks this each time and does not wait to be told:
    /// the user who started us may stop any thread that would tell.
    pub fn on_the_screen(&self) -> bool {
        let ours = self.console.load(Ordering::Acquire);
        ours != 0 && (self.screen)() == Some(ours)
    }

    pub fn light(&self, code: u16) -> bool {
        self.lights.load(Ordering::Relaxed) & (1 << code) != 0
    }
}

struct Reader {
    shared: Arc<Shared>,
    rights: Rights,
    only: Option<&'static [Id]>,
    changes: Changes,
    /// Where the desktop turns our keyboard's lights on and off. It does so for every keyboard.
    lights: OwnedFd,
    keyboards: Vec<Keyboard>,
    /// What the user wants to be left out, as the settings call it.
    left_out: BTreeSet<String>,
    /// Those of them that are plugged in. They are not open: their keys are none of our business.
    closed: Vec<(PathBuf, Plugged)>,
    /// What was read and is still to come, in the order in which it happened, and whether it is of a
    /// keyboard with a pointer.
    events: Vec<(Event, bool)>,
    translator: Translator,
    typist: Sender<Work>,
    work: Vec<Work>,
    tell: Box<dyn FnMut(News) + Send>,
    /// See [`Cmd::Take`].
    take: bool,
    ready_ms: u64,
    repeat: Option<Repeat>,
    recording: Option<Recording>,
    busy: bool,
    /// Devices that we may not open. A new one is among them until the system has set its rights.
    refused: BTreeSet<PathBuf>,
    told: Option<Count>,
    /// Another keyboard is plugged in, or one less, or somebody typed on one for the first time.
    list_changed: bool,
    mode: RunMode,
}

#[derive(Clone, Copy)]
pub struct Options {
    /// Take only keyboards with one of these identities, also those that a program made. Only tests want
    /// that: they leave the keyboard of the computer alone.
    pub only: Option<&'static [Id]>,
    /// How long the desktop needs to find our keyboard; what is typed on it before is lost.
    pub settle_ms: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options { only: None, settle_ms: 700 }
    }
}

/// Start the thread. The keyboards stay where they are until [`Cmd::Take`].
pub fn start(
    shared: Arc<Shared>,
    cfg: Arc<EngineConfig>,
    rights: Rights,
    typist: &Typist,
    work: Sender<Work>,
    options: Options,
    tell: impl FnMut(News) + Send + 'static,
) -> io::Result<JoinHandle<()>> {
    let translator = Translator::new(cfg);
    let mut reader = Reader {
        shared,
        rights,
        only: options.only,
        changes: Changes::watch()?,
        lights: typist.lights()?,
        keyboards: Vec::new(),
        left_out: BTreeSet::new(),
        closed: Vec::new(),
        events: Vec::new(),
        mode: translator.run_mode(),
        translator,
        typist: work,
        work: Vec::new(),
        tell: Box::new(tell),
        take: false,
        ready_ms: now_ms() + options.settle_ms,
        repeat: None,
        recording: None,
        busy: false,
        refused: BTreeSet::new(),
        told: None,
        list_changed: true,
    };
    std::thread::Builder::new().name("ku-keys".into()).spawn(move || {
        let run = std::panic::AssertUnwindSafe(|| reader.run());
        if std::panic::catch_unwind(run).is_err() {
            // The keyboards must not stay with a program that does nothing with them.
            crate::log_error!("the thread that has the keyboards failed");
            std::process::exit(3);
        }
    })
}

impl Reader {
    fn run(&mut self) {
        self.look_at_all();
        loop {
            self.take_or_let_go();
            self.report();
            let ready = self.wait();
            if ready[0] && !self.commands() {
                break;
            }
            if !self.translator.is_idle() {
                self.control(Control::Tick { now_ms: now_ms() });
            }
            if ready[2] {
                self.read_lights();
            }
            if ready[1] {
                // Then the list is another one.
                self.look_at_changes();
                continue;
            }
            if ready[3..].contains(&true) || !self.events.is_empty() {
                self.read();
            }
        }
        self.let_go();
    }

    /// Wait until something happens. For each file: whether there is something to read.
    fn wait(&self) -> Vec<bool> {
        let of = |fd| PollFd::from_borrowed_fd(fd, PollFlags::IN);
        let mut files = vec![of(self.shared.wake.as_fd()), of(self.changes.as_fd()), of(self.lights.as_fd())];
        files.extend(self.keyboards.iter().map(|k| of(k.as_fd())));
        let retry = self.take && self.keyboards.iter().any(|k| !k.is_taken());
        let retry = retry.then(|| match self.ready_ms.saturating_sub(now_ms()) {
            0 => RETRY_MS,
            wait => wait,
        });
        let tick = (!self.translator.is_idle()).then_some(TICK_MS);
        let more = (!self.events.is_empty()).then_some(0);
        let limit = retry.into_iter().chain(tick).chain(more).min();
        let limit =
            limit.map(|ms| Timespec { tv_sec: (ms / 1000) as i64, tv_nsec: (ms % 1000 * 1_000_000) as i64 });
        match poll(&mut files, limit.as_ref()) {
            Ok(_) => files.iter().map(|f| !f.revents().is_empty()).collect(),
            Err(_) => vec![false; files.len()],
        }
    }

    /// `false` at the end.
    fn commands(&mut self) -> bool {
        for cmd in self.shared.commands() {
            match cmd {
                Cmd::Control(c) => self.control(c),
                Cmd::Take(take) => self.take = take,
                Cmd::LeaveOut(which) => self.leave_out(which),
                Cmd::LetGo => {
                    self.everything_up();
                    let _ = self.typist.send(Work::Modifiers);
                }
                Cmd::Repeat(r) => {
                    self.repeat = Some(r);
                    self.keyboards.iter().for_each(|k| k.set_repeat(r));
                }
                Cmd::Record(recording) => {
                    self.everything_up();
                    self.recording = Some(recording);
                }
                Cmd::Ping(t) => self.shared.pong.store(t, Ordering::Release),
                Cmd::End => return false,
            }
        }
        true
    }

    fn control(&mut self, c: Control) {
        self.translator.control(c, &mut self.work);
        self.type_it();
    }

    fn everything_up(&mut self) {
        self.translator.let_go(&mut self.work);
        self.work.push(Work::AllUp);
        self.type_it();
    }

    fn type_it(&mut self) {
        for w in self.work.drain(..) {
            let _ = self.typist.send(w);
        }
        while let Some(e) = self.translator.next_event() {
            if e == EngineEvent::PanicReset {
                let _ = self.typist.send(Work::Modifiers);
            }
            (self.tell)(News::Engine(e));
        }
        let mode = self.translator.run_mode();
        if std::mem::replace(&mut self.mode, mode) != mode {
            (self.tell)(News::Mode(mode));
        }
    }

    fn look_at_all(&mut self) {
        keyboards::devices().into_iter().for_each(|path| self.look_at(path));
    }

    fn look_at(&mut self, path: PathBuf) {
        if self.keyboards.iter().any(|k| k.path == path) || self.closed.iter().any(|(p, _)| *p == path) {
            return;
        }
        self.refused.remove(&path);
        match Keyboard::open(&path, &self.rights, self.only.is_some()) {
            Ok(Some(k)) if k.name == typist::NAME || self.only.is_some_and(|ids| !ids.contains(&k.id)) => {}
            Ok(Some(k)) if self.left_out.contains(&k.known_as()) => self.leave(k),
            Ok(Some(k)) => {
                crate::log_info!("found the keyboard {} ({})", k.name, path.display());
                self.keyboards.push(k);
                self.list_changed = true;
            }
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => drop(self.refused.insert(path)),
            // Not a keyboard, or gone already.
            Ok(None) | Err(_) => {}
        }
    }

    fn look_at_changes(&mut self) {
        for change in self.changes.read() {
            match change {
                Change::Here(path) => self.look_at(path),
                Change::Gone(path) => self.lose(&path),
                Change::Many => {
                    self.closed.clear();
                    self.refused.clear();
                    self.list_changed = true;
                    self.look_at_all();
                }
            }
        }
    }

    /// It is none of our business. This closes it.
    fn leave(&mut self, k: Keyboard) {
        crate::log_info!("the settings leave out the keyboard {} ({})", k.name, k.path.display());
        self.closed.push((k.path.clone(), k.plugged()));
        self.list_changed = true;
    }

    /// The user chose.
    fn leave_out(&mut self, which: BTreeSet<String>) {
        self.left_out = which;
        let is_out = |k: &mut Keyboard| self.left_out.contains(&k.known_as());
        let mut now_out: Vec<Keyboard> = self.keyboards.extract_if(.., is_out).collect();
        if now_out.iter().any(Keyboard::is_taken) {
            // What is down on it comes up where we do not see it.
            self.events.clear();
            self.everything_up();
            keyboards::let_go_of(&mut now_out);
        }
        now_out.into_iter().for_each(|k| self.leave(k));
        let is_back = |(_, k): &mut (PathBuf, Plugged)| !self.left_out.contains(&k.id);
        let back: Vec<_> = self.closed.extract_if(.., is_back).collect();
        back.into_iter().for_each(|(path, _)| self.look_at(path));
    }

    /// A keyboard was unplugged. What is down on it never comes up.
    fn lose(&mut self, path: &Path) {
        self.refused.remove(path);
        if let Some(i) = self.closed.iter().position(|(p, _)| p == path) {
            self.closed.remove(i);
            self.list_changed = true;
        }
        let Some(i) = self.keyboards.iter().position(|k| k.path == path) else { return };
        let k = self.keyboards.remove(i);
        self.list_changed = true;
        crate::log_info!("the keyboard {} is gone", k.name);
        if k.is_taken() && !k.is_idle() {
            self.everything_up();
        }
    }

    fn take_or_let_go(&mut self) {
        if !self.take || !self.shared.on_the_screen() {
            self.let_go();
            return;
        }
        if now_ms() < self.ready_ms {
            return;
        }
        self.busy = false;
        for k in self.keyboards.iter_mut().filter(|k| !k.is_taken()) {
            match k.take() {
                Ok(true) => {
                    crate::log_info!("took {}", k.name);
                    if let Some(r) = self.repeat {
                        k.set_repeat(r);
                    }
                }
                Ok(false) => {}
                Err(e) if e.kind() == io::ErrorKind::ResourceBusy => self.busy = true,
                Err(e) => crate::log_warn!("{} cannot be taken: {e}", k.name),
            }
        }
    }

    fn let_go(&mut self) {
        self.busy = false;
        if self.keyboards.iter().any(Keyboard::is_taken) {
            self.recording = None;
            self.events.clear();
            self.everything_up();
            keyboards::let_go_of(&mut self.keyboards);
            crate::log_info!("let the keyboards go");
        }
    }

    fn report(&mut self) {
        let count = Count {
            found: self.keyboards.len(),
            taken: self.keyboards.iter().filter(|k| k.is_taken()).count(),
            busy: self.busy,
            refused: !self.refused.is_empty() && self.keyboards.is_empty(),
        };
        if self.told.replace(count) != Some(count) {
            (self.tell)(News::Keyboards(count));
        }
        if std::mem::take(&mut self.list_changed) {
            let ours = self.keyboards.iter().map(Keyboard::plugged);
            let all = ours.chain(self.closed.iter().map(|(_, k)| k.clone())).collect();
            (self.tell)(News::Plugged(all));
        }
    }

    fn read_lights(&mut self) {
        let mut buf = [0; sys::EVENT_SIZE * 16];
        while let Ok(n @ 1..) = rustix::io::read(&self.lights, &mut buf) {
            let events = buf[..n].as_chunks().0.iter().map(Event::from_bytes);
            for e in events.filter(|e| e.kind == kind::LED) {
                let lights = self.shared.lights.load(Ordering::Relaxed) & !(1 << e.code);
                self.shared.lights.store(lights | (e.value as u64 & 1) << e.code, Ordering::Relaxed);
            }
        }
    }

    /// The halves of a split keyboard are two keyboards: Shift on one of them is for the letter on the
    /// other. So their events are put in order, and what comes while they are read waits for the next time.
    fn read(&mut self) {
        let until = now_us();
        let mut gone = Vec::new();
        for k in &mut self.keyboards {
            let (mut events, before) = (Vec::new(), k.is_typed_on());
            if k.read(&mut events).is_err() {
                gone.push(k.path.clone());
            }
            self.list_changed |= k.is_typed_on() != before;
            // Of the others the desktop has the keys.
            if k.is_taken() {
                self.events.extend(events.into_iter().map(|e| (e, k.kind == Kind::WithPointer)));
            }
        }
        let too_late = self.events.iter().any(|(e, _)| e.t_us + TOO_LATE_US < until);
        if too_late || !self.events.is_empty() && !self.shared.on_the_screen() {
            self.let_go();
        }
        self.events.sort_by_key(|(e, _)| e.t_us);
        let later = self.events.split_off(self.events.partition_point(|(e, _)| e.t_us <= until));
        let mut pointer = Vec::new();
        for (e, with_pointer) in std::mem::replace(&mut self.events, later) {
            match e.kind {
                kind::KEY if !sys::is_button(e.code) => self.key(&e),
                kind::KEY | kind::REL if with_pointer => pointer.push(e),
                kind::SYN if !pointer.is_empty() => {
                    self.work.push(Work::Pointer(std::mem::take(&mut pointer)));
                    self.type_it();
                }
                _ => {}
            }
        }
        gone.iter().for_each(|path| self.lose(path));
    }

    fn key(&mut self, e: &Event) {
        if let Some(r) = &self.recording {
            // A held key is one key. If nobody listens any more, this one is for the app in front again.
            if (r.goes_on)() && (e.value == 2 || r.to.send((e.code, e.value == 0)).is_ok()) {
                return;
            }
            self.recording = None;
        }
        let context = ContextView::unpack(self.shared.context.load(Ordering::Acquire));
        self.translator.key(e, context, &mut self.work);
        self.type_it();
    }
}
