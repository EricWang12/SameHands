//! The keyboard that nobody sees: what the engine decides is typed on it (uinput), in one thread and in
//! the order in which it was decided.

use crate::reader::Shared;
use crate::sys::{self, BUS_I8042, BUS_USB, Event, Id, KEY_MAX, Keys, Rights, kind};
use crate::translate::{MASK, Work};
use rustix::fd::OwnedFd;
use rustix::fs::{Mode, OFlags};
use samehands_core::Key;
use samehands_core::binding::{Call, ScriptEvent};
use samehands_core::mods::mod_of_key;
use std::io;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::thread::JoinHandle;
use std::time::Duration;

/// The name of our keyboard.
pub const NAME: &str = "Same Hands keyboard";
const POINTER: &str = "Same Hands pointer";

/// The kernel keeps 64 events for a program that reads a keyboard, two for each key, and what does not fit is
/// lost. So after this many keys at once the desktop gets a moment to read them. A shortcut has fewer.
const AT_ONCE: u32 = 8;
const MOMENT_US: u64 = 1000;

/// The lights of a keyboard that the desktop turns on and off: Num Lock, Caps Lock, Scroll Lock.
const LIGHTS: std::ops::Range<u16> = 0..3;

fn device(rights: &Rights, name: &str, bus: u16, events: &[(u16, Vec<u16>)]) -> io::Result<OwnedFd> {
    let flags = OFlags::RDWR | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let fd = rights.with(|| rustix::fs::open("/dev/uinput", flags, Mode::empty()))?;
    sys::create(&fd, name, Id { bus, vendor: 0, product: 0, version: 1 }, events)?;
    Ok(fd)
}

pub struct Typist {
    keyboard: OwnedFd,
    pointer: Option<OwnedFd>,
    /// The keys that are down, and the pointer's buttons.
    down: Keys,
    buttons: Keys,
    /// How many keys there were without a moment between them, and when the last one was.
    at_once: u32,
    last_us: u64,
    rights: Rights,
    shared: Arc<Shared>,
}

impl Typist {
    /// `internal`: this computer has a keyboard built in. Only next to one like it does a laptop turn its
    /// touchpad off while somebody types.
    pub fn new(shared: Arc<Shared>, rights: Rights, internal: bool) -> io::Result<Typist> {
        let keys = (1..=KEY_MAX).filter(|c| !sys::is_button(*c)).collect();
        let bus = if internal { BUS_I8042 } else { BUS_USB };
        let keyboard = device(&rights, NAME, bus, &[(kind::KEY, keys), (kind::LED, LIGHTS.collect())])?;
        let (down, buttons) = (Keys::NONE, Keys::NONE);
        Ok(Typist { keyboard, pointer: None, down, buttons, at_once: 0, last_us: 0, rights, shared })
    }

    /// Where the desktop says which lights it wants.
    pub fn lights(&self) -> io::Result<OwnedFd> {
        self.keyboard.try_clone()
    }

    /// The kernel's name of the keyboard, such as `input12`.
    pub fn device(&self) -> io::Result<String> {
        sys::created_as(&self.keyboard)
    }

    fn key(&mut self, code: u16, down: bool) {
        // A long macro can still go on when another user is at the screen. It must not type there.
        if down && !self.shared.on_the_screen() {
            return;
        }
        // Each key is an event of its own: some programs do not see the order within one.
        if self.down.has(code) != down {
            self.down.set(code, down);
            self.wait_for_the_desktop();
            let _ = sys::write(&self.keyboard, &[Event::new(kind::KEY, code, down as i32)]);
            self.last_us = sys::now_us();
        }
    }

    fn wait_for_the_desktop(&mut self) {
        if sys::now_us().saturating_sub(self.last_us) >= MOMENT_US {
            self.at_once = 0;
        } else if self.at_once == AT_ONCE {
            std::thread::sleep(Duration::from_micros(MOMENT_US));
            self.at_once = 0;
        }
        self.at_once += 1;
    }

    fn all_up(&mut self) {
        for code in self.down.iter() {
            self.key(code, false);
        }
        let buttons: Vec<Event> = self.buttons.iter().map(|b| Event::new(kind::KEY, b, 0)).collect();
        if let Some(p) = self.pointer.as_ref().filter(|_| !buttons.is_empty()) {
            let _ = sys::write(p, &buttons);
            self.buttons = Keys::NONE;
        }
    }

    fn point(&mut self, events: &[Event]) {
        if !self.shared.on_the_screen() {
            return;
        }
        if self.pointer.is_none() {
            let events = [(kind::KEY, (0x110..=0x117).collect()), (kind::REL, (0..16).collect())];
            self.pointer = device(&self.rights, POINTER, BUS_USB, &events).ok();
        }
        if let Some(p) = &self.pointer {
            let _ = sys::write(p, events);
        }
        for e in events.iter().filter(|e| e.kind == kind::KEY) {
            self.buttons.set(e.code, e.value != 0);
        }
    }

    fn work(&mut self, work: Work, tell: &mut impl FnMut(Told)) {
        match work {
            Work::Key { code, down } => self.key(code, down),
            Work::Mask => {
                self.key(MASK, true);
                self.key(MASK, false);
            }
            Work::Script(script) => {
                for e in script.events() {
                    match e {
                        ScriptEvent::Key { key, up } => self.key(key.evdev(), !up),
                        ScriptEvent::WaitMs(ms) => std::thread::sleep(Duration::from_millis(ms as u64)),
                        // A keyboard has no letters, only keys: there are no such scripts on Linux.
                        ScriptEvent::Unicode { .. } => {}
                    }
                }
            }
            Work::Pointer(events) => self.point(&events),
            Work::AllUp => self.all_up(),
            Work::Modifiers => {
                for code in (1..=KEY_MAX).filter(|c| Key::from_evdev(*c).and_then(mod_of_key).is_some()) {
                    // Alone, some of them mean something.
                    [(code, true), (MASK, true), (MASK, false), (code, false)]
                        .into_iter()
                        .for_each(|(c, down)| self.key(c, down));
                }
            }
            Work::Call(c) => tell(Told::Call(c)),
            Work::Notice(n) => tell(Told::Notice(n)),
            Work::End => {}
        }
    }

    /// Work until [`Work::End`] comes.
    pub fn start(
        mut self,
        work: Receiver<Work>,
        mut tell: impl FnMut(Told) + Send + 'static,
    ) -> io::Result<JoinHandle<()>> {
        std::thread::Builder::new().name("ku-type".into()).spawn(move || {
            for w in work {
                if matches!(w, Work::End) {
                    break;
                }
                self.work(w, &mut tell);
            }
            self.all_up();
        })
    }
}

/// What a decision of the engine asks of others, once the keys before it are typed.
pub enum Told {
    Call(Call),
    Notice(Arc<str>),
}
