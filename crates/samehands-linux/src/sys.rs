//! The kernel's side: reading keyboards (evdev), typing on one of our own (uinput), and the rights of a
//! thread. Codes and structures are those of `linux/input.h` and `linux/uinput.h`.

use rustix::fd::{AsFd, OwnedFd};
use rustix::ioctl::{IntegerSetter, NoArg, Opcode, Setter, Updater, ioctl, opcode};
use rustix::process::{Gid, getegid, getgid};
use rustix::thread::set_thread_res_gid;
use rustix::time::{ClockId, clock_gettime};
use std::io;

#[cfg(not(target_pointer_width = "64"))]
compile_error!("the kernel's input events are read as those of a 64-bit computer");

/// Kinds of events.
pub mod kind {
    pub const SYN: u16 = 0;
    pub const KEY: u16 = 1;
    pub const REL: u16 = 2;
    pub const LED: u16 = 0x11;
    pub const REP: u16 = 0x14;
}

/// The end of what happened at one moment.
pub const SYN_REPORT: u16 = 0;
/// Events were lost: everything up to the next report is worthless.
pub const SYN_DROPPED: u16 = 3;

pub const LED_NUM_LOCK: u16 = 0;
pub const LED_CAPS_LOCK: u16 = 1;

/// A code that no program knows as a key.
pub const KEY_UNKNOWN: u16 = 240;

/// The highest code a key can have.
pub const KEY_MAX: u16 = 0x2ff;

/// Buttons, among the key codes: those of mice, pads and pens, then those of game controllers.
const BUTTONS: [std::ops::RangeInclusive<u16>; 3] = [0x100..=0x15f, 0x220..=0x223, 0x2c0..=0x2e7];

pub fn is_button(code: u16) -> bool {
    BUTTONS.iter().any(|b| b.contains(&code))
}

/// The keys with letters on a US keyboard.
pub fn is_letter(code: u16) -> bool {
    matches!(code, 16..=25 | 30..=38 | 44..=50)
}

/// One change of a key, light, wheel…
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Event {
    /// Microseconds on the clock of [`now_us`].
    pub t_us: u64,
    pub kind: u16,
    pub code: u16,
    pub value: i32,
}

pub const EVENT_SIZE: usize = 24;

impl Event {
    /// For writing: the kernel fills in the time.
    pub fn new(kind: u16, code: u16, value: i32) -> Event {
        Event { t_us: 0, kind, code, value }
    }

    pub fn from_bytes(b: &[u8; EVENT_SIZE]) -> Event {
        let time = |at: usize| i64::from_ne_bytes(b[at..at + 8].try_into().unwrap());
        Event {
            t_us: (time(0) * 1_000_000 + time(8)) as u64,
            kind: u16::from_ne_bytes([b[16], b[17]]),
            code: u16::from_ne_bytes([b[18], b[19]]),
            value: i32::from_ne_bytes(b[20..].try_into().unwrap()),
        }
    }

    pub fn to_bytes(self) -> [u8; EVENT_SIZE] {
        let mut b = [0; EVENT_SIZE];
        b[16..18].copy_from_slice(&self.kind.to_ne_bytes());
        b[18..20].copy_from_slice(&self.code.to_ne_bytes());
        b[20..].copy_from_slice(&self.value.to_ne_bytes());
        b
    }
}

/// Microseconds since the computer started, as in the events of a device after [`use_our_clock`].
pub fn now_us() -> u64 {
    let t = clock_gettime(ClockId::Monotonic);
    t.tv_sec as u64 * 1_000_000 + t.tv_nsec as u64 / 1000
}

pub fn now_ms() -> u64 {
    now_us() / 1000
}

/// Write events, and say that they belong together.
pub fn write(fd: impl AsFd, events: &[Event]) -> io::Result<()> {
    let end = Event::new(kind::SYN, SYN_REPORT, 0);
    let bytes: Vec<u8> = events.iter().chain([&end]).flat_map(|e| e.to_bytes()).collect();
    rustix::io::write(fd, &bytes)?;
    Ok(())
}

/// A set of codes, as the kernel gives it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bits<const N: usize>(pub [u8; N]);

/// All keys and buttons.
pub type Keys = Bits<96>;

impl<const N: usize> Bits<N> {
    pub const NONE: Bits<N> = Bits([0; N]);

    pub fn has(&self, code: u16) -> bool {
        self.0.get(code as usize / 8).is_some_and(|b| b & (1 << (code % 8)) != 0)
    }

    pub fn set(&mut self, code: u16, on: bool) {
        if let Some(b) = self.0.get_mut(code as usize / 8) {
            *b = *b & !(1 << (code % 8)) | (on as u8) << (code % 8);
        }
    }

    pub fn iter(self) -> impl Iterator<Item = u16> {
        (0..N as u16 * 8).filter(move |c| self.has(*c))
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|b| *b == 0)
    }
}

impl<const N: usize> FromIterator<u16> for Bits<N> {
    fn from_iter<I: IntoIterator<Item = u16>>(codes: I) -> Self {
        let mut bits = Bits::NONE;
        codes.into_iter().for_each(|c| bits.set(c, true));
        bits
    }
}

/// What a device can send.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Caps {
    pub keys: Keys,
    pub rel: Bits<8>,
    pub abs: Bits<8>,
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Id {
    pub bus: u16,
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
}

pub const BUS_USB: u16 = 0x03;
pub const BUS_BLUETOOTH: u16 = 0x05;
/// The keyboard of a laptop.
pub const BUS_I8042: u16 = 0x11;

/// Ask a device: the answer is written over `$blank`.
macro_rules! ask {
    ($fd:expr, $number:expr, $t:ty, $blank:expr) => {{
        const CODE: Opcode = opcode::read::<$t>(b'E', $number);
        let mut answer: $t = $blank;
        // SAFETY: the request says how long `answer` is, and any bytes are a valid answer.
        match unsafe { ioctl($fd, Updater::<CODE, $t>::new(&mut answer)) } {
            Ok(()) => Ok(answer),
            Err(e) => Err(io::Error::from(e)),
        }
    }};
}

pub fn caps(fd: impl AsFd) -> io::Result<Caps> {
    let fd = fd.as_fd();
    Ok(Caps {
        keys: Bits(ask!(fd, 0x21, [u8; 96], [0; 96])?),
        rel: Bits(ask!(fd, 0x22, [u8; 8], [0; 8])?),
        abs: Bits(ask!(fd, 0x23, [u8; 8], [0; 8])?),
    })
}

pub fn id(fd: impl AsFd) -> io::Result<Id> {
    ask!(fd, 0x02, Id, Id::default())
}

fn text(bytes: [u8; 128]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

pub fn name(fd: impl AsFd) -> io::Result<String> {
    ask!(fd, 0x06, [u8; 128], [0; 128]).map(text)
}

/// Where it is plugged in, and which of the devices there it is. Empty if nobody knows.
pub fn port(fd: impl AsFd) -> String {
    ask!(fd, 0x07, [u8; 128], [0; 128]).map(text).unwrap_or_default()
}

/// Its own address or serial number. Empty if it has none.
pub fn serial(fd: impl AsFd) -> String {
    ask!(fd, 0x08, [u8; 128], [0; 128]).map(text).unwrap_or_default()
}

/// The keys that are down now. Events about keys that wait to be read are dropped.
pub fn keys_down(fd: impl AsFd) -> io::Result<Keys> {
    ask!(fd, 0x18, [u8; 96], [0; 96]).map(Bits)
}

/// Take a device: from now on its events come to us alone, until we let it go or end.
pub fn grab(fd: impl AsFd, take: bool) -> io::Result<()> {
    const CODE: Opcode = opcode::write::<i32>(b'E', 0x90);
    // SAFETY: this request takes a number, not a pointer.
    Ok(unsafe { ioctl(fd, IntegerSetter::<CODE>::new_usize(take as usize)) }?)
}

/// Give the times of events on the clock of [`now_us`].
pub fn use_our_clock(fd: impl AsFd) -> io::Result<()> {
    const CODE: Opcode = opcode::write::<i32>(b'E', 0xa0);
    // SAFETY: the kernel reads one number.
    Ok(unsafe { ioctl(fd, Setter::<CODE, i32>::new(ClockId::Monotonic as i32)) }?)
}

/// How a key that is held repeats: after how many milliseconds, and how often.
pub type Repeat = [u32; 2];

pub fn repeat(fd: impl AsFd) -> io::Result<Repeat> {
    ask!(fd, 0x03, Repeat, [0; 2])
}

pub fn set_repeat(fd: impl AsFd, repeat: Repeat) -> io::Result<()> {
    const CODE: Opcode = opcode::write::<Repeat>(b'E', 0x03);
    // SAFETY: the kernel reads two numbers.
    unsafe { ioctl(&fd, Setter::<CODE, Repeat>::new(repeat)) }?;
    // The kernel makes events of that and leaves them open: a key that comes later would get their time.
    write(fd, &[])
}

#[repr(C)]
struct UinputSetup {
    id: Id,
    name: [u8; 80],
    effects: u32,
}

/// Make a device of our own out of an open `/dev/uinput`. It is gone when `fd` is closed.
pub fn create(fd: &OwnedFd, name: &str, id: Id, events: &[(u16, Vec<u16>)]) -> io::Result<()> {
    const EVENTS: Opcode = opcode::write::<i32>(b'U', 100);
    const KEYS: Opcode = opcode::write::<i32>(b'U', 101);
    const RELS: Opcode = opcode::write::<i32>(b'U', 102);
    const LEDS: Opcode = opcode::write::<i32>(b'U', 105);
    const SETUP: Opcode = opcode::write::<UinputSetup>(b'U', 3);
    const CREATE: Opcode = opcode::none(b'U', 1);
    for (kind, codes) in events {
        // SAFETY: these requests take a number, not a pointer.
        unsafe {
            ioctl(fd, IntegerSetter::<EVENTS>::new_usize(*kind as usize))?;
            for code in codes.iter().map(|c| *c as usize) {
                match *kind {
                    kind::KEY => ioctl(fd, IntegerSetter::<KEYS>::new_usize(code))?,
                    kind::REL => ioctl(fd, IntegerSetter::<RELS>::new_usize(code))?,
                    kind::LED => ioctl(fd, IntegerSetter::<LEDS>::new_usize(code))?,
                    _ => {}
                }
            }
        }
    }
    let mut setup = UinputSetup { id, name: [0; 80], effects: 0 };
    let length = name.len().min(79);
    setup.name[..length].copy_from_slice(&name.as_bytes()[..length]);
    // SAFETY: the kernel reads the structure of this request; the second one takes nothing.
    unsafe {
        ioctl(fd, Setter::<SETUP, UinputSetup>::new(setup))?;
        ioctl(fd, NoArg::<CREATE>::new())?;
    }
    Ok(())
}

/// The kernel's name of a device made with [`create`], such as `input12`.
pub fn created_as(fd: &OwnedFd) -> io::Result<String> {
    const CODE: Opcode = opcode::read::<[u8; 64]>(b'U', 44);
    let mut name = [0u8; 64];
    // SAFETY: the request says how long `name` is, and any bytes are valid.
    unsafe { ioctl(fd, Updater::<CODE, [u8; 64]>::new(&mut name)) }?;
    let end = name.iter().position(|b| *b == 0).unwrap_or(name.len());
    Ok(String::from_utf8_lossy(&name[..end]).into_owned())
}

/// The group that the program file brings along (setgid), for opening keyboards. It is put away before
/// anything else happens, and only [`Rights::with`] takes it out: for one thread, for one moment.
#[derive(Clone, Copy, Debug)]
pub struct Rights {
    own: Gid,
    lent: Option<Gid>,
}

impl Rights {
    /// Call this before the first thread starts: a thread begins with the rights of the one that starts
    /// it. Programs that we start get nothing.
    pub fn put_away() -> io::Result<Rights> {
        let (own, lent) = (getgid(), getegid());
        if own != lent {
            // Only this order keeps it within reach (the last one is the "saved" group).
            set_thread_res_gid(own, own, lent)?;
        }
        Ok(Rights { own, lent: (own != lent).then_some(lent) })
    }

    pub fn has_any(&self) -> bool {
        self.lent.is_some()
    }

    pub fn with<T>(&self, open: impl FnOnce() -> T) -> T {
        let Some(lent) = self.lent else { return open() };
        let taken = set_thread_res_gid(None, lent, None);
        let result = open();
        if taken.is_ok() && set_thread_res_gid(None, self.own, None).is_err() {
            // This thread must not go on with them.
            std::process::abort();
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_are_what_the_kernel_writes() {
        // struct input_event { struct timeval time; __u16 type, code; __s32 value; }
        let mut bytes = [0; EVENT_SIZE];
        bytes[0] = 2;
        bytes[8..12].copy_from_slice(&345_678i32.to_ne_bytes());
        (bytes[16], bytes[18]) = (1, 30);
        bytes[20..].copy_from_slice(&(-3i32).to_ne_bytes());
        let e = Event::from_bytes(&bytes);
        assert_eq!(e, Event { t_us: 2_345_678, kind: kind::KEY, code: 30, value: -3 });
        bytes[..16].fill(0);
        assert_eq!(e.to_bytes(), bytes);
        assert_eq!(std::mem::size_of::<UinputSetup>(), 92);
    }

    #[test]
    fn a_set_of_codes() {
        let mut keys: Keys = [1, 30, 767].into_iter().collect();
        assert!(keys.has(1) && keys.has(767) && !keys.has(2) && !keys.has(768));
        keys.set(30, false);
        keys.set(9999, true);
        assert_eq!(keys.iter().collect::<Vec<_>>(), [1, 767]);
        assert!(!keys.is_empty() && Keys::NONE.is_empty());
    }

    #[test]
    fn without_lent_rights_everything_goes_on() {
        let rights = Rights::put_away().unwrap();
        assert!(!rights.has_any());
        assert_eq!(rights.with(|| 5), 5);
    }
}
