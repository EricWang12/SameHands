//! The keyboards of this computer: which devices are some, taking them, and what comes from them.

use crate::sys::{self, BUS_I8042, Caps, EVENT_SIZE, Event, Id, Keys, Repeat, Rights, kind, now_us};
use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::fs::inotify::{self, ReadFlags, WatchFlags};
use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;
use samehands_core::Key;
use std::io;
use std::path::{Path, PathBuf};

/// Where the kernel puts the input devices.
pub const FOLDER: &str = "/dev/input";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Keyboard,
    /// With a touchpad or the like in the same device: who takes one has the other as well.
    WithPointer,
    /// Not a keyboard, or none that a person types on.
    Other,
}

/// `sysfs`: where the kernel lists the device.
fn kind_of(caps: &Caps, sysfs: &str) -> Kind {
    const SPACE: u16 = 57;
    const ENTER: u16 = 28;
    let letters = (0..=SPACE).filter(|k| sys::is_letter(*k));
    let typing = letters.chain([ENTER, SPACE]).all(|k| caps.keys.has(k));
    let touch = caps.abs.has(0) && caps.abs.has(1);
    if !typing || touch || made_by_a_program(sysfs) {
        Kind::Other
    } else if caps.rel.has(0) && caps.rel.has(1) {
        Kind::WithPointer
    } else {
        Kind::Keyboard
    }
}

/// Such as ours, or that of another program that changes keys. Bluetooth keyboards are made by a program
/// too, but under a name of their own.
fn made_by_a_program(sysfs: &str) -> bool {
    sysfs.starts_with("/sys/devices/virtual/") && !sysfs.contains("/uhid/")
}

/// A keyboard that is plugged in, for the user to choose.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Plugged {
    /// What the settings call it, in small letters.
    pub id: String,
    pub name: String,
    /// The same for all devices of one keyboard, and another for another keyboard of the same model.
    pub place: String,
    /// A letter was typed on it.
    pub typed: bool,
}

/// What the settings call a keyboard. One keyboard can be two devices with different names, but the
/// numbers of its maker and product are the same.
fn known_as(id: &Id, name: &str) -> String {
    match (id.vendor, id.product) {
        (0, 0) => name.to_ascii_lowercase(),
        (vendor, product) => format!("{vendor:04x}:{product:04x}"),
    }
}

/// See [`Plugged::place`]. `port` ends with the number of the device in it, as in `usb-0000:00:14.0-3/input1`.
fn place(port: &str, serial: &str) -> String {
    let port = port.split("/input").next().unwrap_or_default();
    format!("{port} {serial}")
}

/// What people call it. `laptop`: this computer is one.
fn label(id: &Id, name: &str, laptop: bool) -> String {
    if id.bus == BUS_I8042 {
        return if laptop { "Built-in keyboard" } else { "PS/2 keyboard" }.into();
    }
    // The kernel writes the maker in front of a name that can begin with it already.
    let name = name.trim().replace(" Inc. ", " ");
    match name.split_once(' ') {
        Some((maker, rest)) if rest.split(' ').next() == Some(maker) => rest.into(),
        _ if name.is_empty() => "Keyboard".into(),
        _ => name,
    }
}

/// The computer says that it is one that people carry around.
fn is_laptop() -> bool {
    let kind = std::fs::read_to_string("/sys/class/dmi/id/chassis_type").unwrap_or_default();
    // Portable, laptop, notebook, handheld, sub-notebook, tablet, convertible, detachable.
    ["8", "9", "10", "11", "14", "30", "31", "32"].contains(&kind.trim())
}

/// An open keyboard.
pub struct Keyboard {
    pub path: PathBuf,
    pub name: String,
    pub id: Id,
    pub kind: Kind,
    /// See [`Plugged::place`].
    place: String,
    /// A letter was typed on it since it is open.
    typed: bool,
    fd: OwnedFd,
    taken: bool,
    /// How its keys repeat when we do not have it.
    repeat: Option<Repeat>,
    /// The keys that are down, as far as was read.
    down: Keys,
}

impl AsFd for Keyboard {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

impl Keyboard {
    /// `None` if the device is no keyboard. `any`: also one that a program made (for tests).
    pub fn open(path: &Path, rights: &Rights, any: bool) -> io::Result<Option<Keyboard>> {
        let flags = OFlags::RDWR | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let fd = rights.with(|| rustix::fs::open(path, flags, Mode::empty()))?;
        let caps = sys::caps(&fd)?;
        let sysfs = if any { String::new() } else { sysfs_of(path) };
        let kind = kind_of(&caps, &sysfs);
        if kind == Kind::Other {
            return Ok(None);
        }
        sys::use_our_clock(&fd)?;
        let (name, id) = (sys::name(&fd)?, sys::id(&fd)?);
        let (path, place) = (path.to_owned(), place(&sys::port(&fd), &sys::serial(&fd)));
        let (typed, taken, repeat, down) = (false, false, None, Keys::NONE);
        Ok(Some(Keyboard { path, name, id, kind, place, typed, fd, taken, repeat, down }))
    }

    /// What the settings call it.
    pub fn known_as(&self) -> String {
        known_as(&self.id, &self.name)
    }

    pub fn plugged(&self) -> Plugged {
        Plugged {
            id: self.known_as(),
            name: label(&self.id, &self.name, is_laptop()),
            place: self.place.clone(),
            typed: self.typed,
        }
    }

    pub fn is_typed_on(&self) -> bool {
        self.typed
    }

    pub fn is_taken(&self) -> bool {
        self.taken
    }

    /// Take it: nobody else gets its keys then. Not while one is down (`false`), or whoever saw it go
    /// down would never see it come up.
    pub fn take(&mut self) -> io::Result<bool> {
        if self.taken {
            return Ok(true);
        }
        if !sys::keys_down(&self.fd)?.is_empty() {
            return Ok(false);
        }
        sys::grab(&self.fd, true)?;
        // What still waits is from before: the desktop has it.
        self.waiting()?;
        if !sys::keys_down(&self.fd)?.is_empty() {
            sys::grab(&self.fd, false)?;
            return Ok(false);
        }
        (self.taken, self.down) = (true, Keys::NONE);
        self.repeat = sys::repeat(&self.fd).ok();
        Ok(true)
    }

    pub fn let_go(&mut self) {
        if std::mem::take(&mut self.taken) {
            if let Some(r) = self.repeat.take() {
                let _ = sys::set_repeat(&self.fd, r);
            }
            let _ = sys::grab(&self.fd, false);
        }
    }

    /// Repeat held keys like this for as long as we have it.
    pub fn set_repeat(&self, repeat: Repeat) {
        if self.taken && self.repeat.is_some() {
            let _ = sys::set_repeat(&self.fd, repeat);
        }
    }

    /// What happened since the last call.
    pub fn read(&mut self, events: &mut Vec<Event>) -> io::Result<()> {
        let new = self.waiting()?;
        let is_gap = |e: &Event| e.kind == kind::SYN && e.code == sys::SYN_DROPPED;
        let Some(first) = new.iter().position(is_gap) else {
            self.follow(&new, events);
            return Ok(());
        };
        // Events are missing between the first gap and what comes after the last one.
        let last = new.iter().rposition(is_gap).unwrap_or(first);
        let (before, after) = (&new[..first], &new[last + 1..]);
        // The time from before the question: what happens after the answer has a later one.
        let (t_us, now) = (now_us(), sys::keys_down(&self.fd)?);
        self.follow(before, events);
        self.catch_up(state_before(after, now), new[last].t_us, events);
        self.follow(after, events);
        // Since they were read, more may have come, and asking for the keys drops it.
        self.catch_up(now, t_us, events);
        Ok(())
    }

    fn follow(&mut self, new: &[Event], events: &mut Vec<Event>) {
        for e in new.iter().filter(|e| e.kind == kind::KEY) {
            self.down.set(e.code, e.value != 0);
            self.typed |= sys::is_letter(e.code);
        }
        events.extend_from_slice(new);
    }

    /// Turn what is different in `to` into events: first what came up, then what went down, modifiers
    /// before the others.
    fn catch_up(&mut self, to: Keys, t_us: u64, events: &mut Vec<Event>) {
        let mut changes: Vec<u16> = (0..=sys::KEY_MAX).filter(|c| self.down.has(*c) != to.has(*c)).collect();
        let is_modifier = |c| Key::from_evdev(c).is_some_and(Key::is_modifier);
        changes.sort_by_key(|c| (to.has(*c), !is_modifier(*c)));
        events.extend(
            changes.into_iter().map(|c| Event { t_us, ..Event::new(kind::KEY, c, to.has(c) as i32) }),
        );
        self.down = to;
    }

    /// Everything that waits to be read.
    fn waiting(&self) -> io::Result<Vec<Event>> {
        let mut events = Vec::new();
        let mut buf = [0; EVENT_SIZE * 64];
        loop {
            match rustix::io::read(&self.fd, &mut buf) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => events.extend(buf[..n].as_chunks().0.iter().map(Event::from_bytes)),
                Err(Errno::INTR) => {}
                Err(Errno::AGAIN) => return Ok(events),
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// No key is down.
    pub fn is_idle(&self) -> bool {
        self.down.is_empty()
    }
}

/// Let go of all of them at once. The kernel needs some milliseconds for each, and what is typed meanwhile
/// on one that is still ours reaches nobody.
pub fn let_go_of(keyboards: &mut [Keyboard]) {
    std::thread::scope(|s| {
        for k in keyboards.iter_mut().filter(|k| k.taken) {
            s.spawn(|| k.let_go());
        }
    });
}

/// The keys that were down before `events`, if `now` are down after them.
fn state_before(events: &[Event], now: Keys) -> Keys {
    let mut keys = now;
    // Before a key went down it was up; before it came up, or repeated, it was down.
    for e in events.iter().rev().filter(|e| e.kind == kind::KEY) {
        keys.set(e.code, e.value != 1);
    }
    keys
}

/// `/sys/devices/…/input5` for `/dev/input/event5`.
fn sysfs_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    let link = Path::new("/sys/class/input").join(name).join("device");
    std::fs::canonicalize(link).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The devices in [`FOLDER`].
pub fn devices() -> Vec<PathBuf> {
    let names = std::fs::read_dir(FOLDER).into_iter().flatten().flatten().map(|e| e.path());
    let mut all: Vec<PathBuf> = names.filter(|p| is_device(p)).collect();
    all.sort();
    all
}

fn is_device(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n.to_string_lossy().starts_with("event"))
}

#[derive(PartialEq, Eq, Debug)]
pub enum Change {
    /// It is new, or its rights changed.
    Here(PathBuf),
    Gone(PathBuf),
    /// Too much at once: look at all of them.
    Many,
}

/// Tells when devices come and go.
pub struct Changes(OwnedFd);

impl AsFd for Changes {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Changes {
    pub fn watch() -> io::Result<Changes> {
        let fd = inotify::init(inotify::CreateFlags::NONBLOCK | inotify::CreateFlags::CLOEXEC)?;
        // A new device belongs to root for a moment; the rights we need come as a change of attributes.
        inotify::add_watch(&fd, FOLDER, WatchFlags::CREATE | WatchFlags::ATTRIB | WatchFlags::DELETE)?;
        Ok(Changes(fd))
    }

    pub fn read(&self) -> Vec<Change> {
        let mut buf = [std::mem::MaybeUninit::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.0, &mut buf);
        let mut changes = Vec::new();
        while let Ok(e) = reader.next() {
            if e.events().contains(ReadFlags::QUEUE_OVERFLOW) {
                changes.push(Change::Many);
                continue;
            }
            let Some(name) = e.file_name() else { continue };
            let path = Path::new(FOLDER).join(&*name.to_string_lossy());
            if is_device(&path) {
                let gone = e.events().contains(ReadFlags::DELETE);
                changes.push(if gone { Change::Gone(path) } else { Change::Here(path) });
            }
        }
        changes
    }
}

/// How the Apple keyboard is connected, if there is one. Everybody may know that.
pub fn apple() -> Option<&'static str> {
    apple_in(&std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default())
}

fn apple_in(devices: &str) -> Option<&'static str> {
    devices.split("\n\n").find_map(|d| {
        let line = |start: &str| d.lines().find_map(|l| l.strip_prefix(start)).unwrap_or_default();
        let id = line("I: ");
        // The kernel's own shortcuts are only for devices with an Alt key: not for mice and touchpads.
        let typing = line("H: Handlers=").split(' ').any(|h| h == "sysrq");
        if !typing || !["Vendor=05ac", "Vendor=004c"].iter().any(|v| id.contains(v)) {
            return None;
        }
        Some(match id.split(' ').next() {
            Some("Bus=0003") => "USB",
            Some("Bus=0005") => "Bluetooth",
            _ => "built in",
        })
    })
}

/// Programs that change keys, as far as their names are known, and that run now.
pub fn rivals() -> Vec<String> {
    const KNOWN: [&str; 9] =
        ["keyd", "kanata", "kmonad", "xremap", "evremap", "input-remapper", "hawck", "xkeysnail", "xwaykeyz"];
    let running = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let names: Vec<String> =
        running.filter_map(|p| std::fs::read_to_string(p.path().join("comm")).ok()).collect();
    let runs = |known: &&str| names.iter().any(|n| n.starts_with(*known));
    KNOWN.iter().filter(|k| runs(k)).map(|k| k.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const USB: &str =
        "/sys/devices/pci0000:00/0000:00:14.0/usb1/1-2/1-2:1.0/0003:05AC:024F.0001/input/input5";

    fn caps(keys: impl IntoIterator<Item = u16>, rel: &[u16], abs: &[u16]) -> Caps {
        let set = |codes: &[u16]| codes.iter().copied().collect();
        Caps { keys: keys.into_iter().collect(), rel: set(rel), abs: set(abs) }
    }

    #[test]
    fn a_keyboard_is_what_a_person_types_on() {
        let keyboard = || 1..=127;
        assert_eq!(kind_of(&caps(keyboard(), &[], &[]), USB), Kind::Keyboard);
        // Volume keys, a power button, a mouse with a few keys.
        assert_eq!(kind_of(&caps([113, 114, 115], &[], &[]), USB), Kind::Other);
        assert_eq!(kind_of(&caps((1..=10).chain([0x110, 0x111]), &[0, 1, 8], &[]), USB), Kind::Other);
        assert_eq!(kind_of(&caps(keyboard(), &[], &[0, 1]), USB), Kind::Other);
        // A wheel or a volume knob is no pointer.
        assert_eq!(kind_of(&caps(keyboard(), &[6, 8], &[]), USB), Kind::Keyboard);
        assert_eq!(kind_of(&caps(keyboard(), &[0, 1, 8], &[]), USB), Kind::WithPointer);
    }

    fn id(bus: u16, vendor: u16, product: u16) -> Id {
        Id { bus, vendor, product, version: 0x111 }
    }

    /// Whatever its name is: the settings must not leave out one half of a keyboard.
    #[test]
    fn the_settings_know_a_keyboard_by_its_maker_and_product() {
        for name in ["Razer Razer BlackWidow", "Razer Razer BlackWidow Keyboard"] {
            assert_eq!(known_as(&id(sys::BUS_USB, 0x1532, 0xb), name), "1532:000b");
        }
        assert_eq!(known_as(&id(6, 0, 0), "Cros EC"), "cros ec", "without numbers");
        assert_eq!(known_as(&id(6, 0, 1), "x"), "0000:0001");
    }

    /// How the kernel writes it for USB, for an old plug, for a receiver with two keyboards, and for Bluetooth.
    #[test]
    fn devices_of_one_keyboard_are_in_one_place() {
        let (a, b) = ("usb-0000:00:14.0-3/input0", "usb-0000:00:14.0-3/input1");
        assert_eq!(place(a, ""), place(b, ""));
        assert_ne!(place(a, ""), place("usb-0000:00:14.0-4/input0", ""));
        assert_ne!(place(a, ""), place("isa0060/serio0/input0", ""));
        let receiver = |i, uniq| place(&format!("usb-0000:00:14.0-2/input2:{i}"), uniq);
        assert_ne!(receiver(1, "a5-31"), receiver(2, "a5-32"));
        let adapter = "10:20:30:40:50:60";
        assert_ne!(place(adapter, "aa:00:00:00:00:01"), place(adapter, "aa:00:00:00:00:02"));
    }

    #[test]
    fn people_see_a_name_that_they_know() {
        let usb = |name| label(&id(sys::BUS_USB, 1, 2), name, true);
        assert_eq!(usb("Keychron Keychron K8 Pro"), "Keychron K8 Pro");
        assert_eq!(usb("Apple Inc. Magic Keyboard"), "Apple Magic Keyboard");
        assert_eq!(usb("Logitech USB Receiver"), "Logitech USB Receiver");
        assert_eq!(usb("Key Keyboard"), "Key Keyboard");
        assert_eq!(usb("K270"), "K270");
        assert_eq!(usb(" "), "Keyboard");
        let old = |laptop| label(&id(BUS_I8042, 1, 1), "AT Translated Set 2 keyboard", laptop);
        assert_eq!((old(true), old(false)), ("Built-in keyboard".into(), "PS/2 keyboard".into()));
    }

    #[test]
    fn keyboards_made_by_programs_are_left_alone() {
        let keyboard = caps(1..=127, &[], &[]);
        let kind = |sysfs| kind_of(&keyboard, sysfs);
        assert_eq!(kind("/sys/devices/virtual/input/input7"), Kind::Other);
        assert_eq!(
            kind("/sys/devices/virtual/misc/uhid/0005:004C:0267.0003/input/input9"),
            Kind::Keyboard,
            "Bluetooth"
        );
        assert_eq!(kind(""), Kind::Keyboard);
    }

    #[test]
    fn what_was_down_before_some_events() {
        let key = |code, value| Event::new(kind::KEY, code, value);
        let before = |events: &[Event], now: &[u16]| {
            state_before(events, now.iter().copied().collect()).iter().collect::<Vec<_>>()
        };
        assert_eq!(before(&[], &[30]), [30]);
        assert_eq!(before(&[key(30, 1)], &[30, 42]), [42]);
        assert_eq!(before(&[key(30, 0)], &[42]), [30, 42]);
        assert_eq!(before(&[key(30, 2), key(30, 0), key(30, 1)], &[30]), [30]);
        assert_eq!(before(&[key(30, 1), key(30, 0)], &[]), [0u16; 0]);
    }

    #[test]
    fn only_event_files_are_devices() {
        let is = |name: &str| is_device(&Path::new(FOLDER).join(name));
        assert!(is("event0") && is("event12"));
        assert!(!is("mice") && !is("js0") && !is("by-id"));
    }

    #[test]
    fn an_apple_keyboard_is_known_by_its_maker() {
        let device = |bus: &str, vendor: &str, handlers: &str| {
            format!(
                "I: Bus={bus} Vendor={vendor} Product=0250 Version=0111\nN: Name=\"x\"\nH: Handlers={handlers} \nB: EV=120013\n\n"
            )
        };
        let other = device("0003", "046d", "sysrq kbd leds event2");
        let mouse = device("0005", "05ac", "mouse0 event5");
        assert_eq!(apple_in(&format!("{other}{mouse}")), None);
        for (bus, name) in [("0003", "USB"), ("0005", "Bluetooth"), ("001c", "built in")] {
            assert_eq!(apple_in(&format!("{other}{}", device(bus, "05ac", "sysrq kbd event3"))), Some(name));
        }
        assert_eq!(apple_in(&device("0005", "004c", "sysrq kbd event3")), Some("Bluetooth"));
        assert_eq!(apple_in(""), None);
    }
}
