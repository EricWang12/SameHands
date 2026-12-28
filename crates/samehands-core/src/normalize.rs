//! Normalizer (design §4.5, pure): raw hook fields -> what the engine needs.

use crate::config::BelowHookFacts;
use crate::key::Key;
use crate::marker::Marker;

/// `KBDLLHOOKSTRUCT.flags` bits.
pub mod llkhf {
    pub const EXTENDED: u32 = 0x01;
    pub const LOWER_IL_INJECTED: u32 = 0x02;
    pub const INJECTED: u32 = 0x10;
    pub const ALTDOWN: u32 = 0x20;
    pub const UP: u32 = 0x80;
}

const VK_PACKET: u32 = 0xE7;
const VK_NUMLOCK: u32 = 0x90;
const VK_PAUSE: u32 = 0x13;
const VK_RSHIFT: u32 = 0xA1;

/// The raw fields of one low-level keyboard event.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KbdRaw {
    pub vk: u32,
    pub scan: u32,
    pub flags: u32,
    pub extra: u64,
    pub t_ms: u64,
}

impl KbdRaw {
    #[inline]
    pub fn is_up(&self) -> bool {
        self.flags & llkhf::UP != 0
    }
    #[inline]
    pub fn is_injected(&self) -> bool {
        self.flags & (llkhf::INJECTED | llkhf::LOWER_IL_INJECTED) != 0
    }
}

/// A normalized key event.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct KeyInput {
    /// What the user pressed (physical key, after the premap): roles and matching use this.
    pub key: Key,
    /// What Windows thinks is pressed: suppress/restore and masking use this.
    pub os_key: Key,
    /// Layout-resolved virtual key reported by the hook.
    pub vk: u8,
    pub up: bool,
    pub t_ms: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Normalized {
    /// Our own injected event (current nonce): advances the echo barrier, passes.
    OwnEcho {
        seq: u32,
        flags: u8,
    },
    /// Our tag with another nonce (a previous worker or supervisor recovery): passes; OS model only.
    OtherEcho(Option<KeyInput>),
    /// Not a real key (AltGr's fake LCtrl, fake shifts, VK_PACKET, vk 0xFF): passes untracked.
    Phantom,
    /// Another tool's injected input: passes untranslated; OS model only.
    Foreign(KeyInput),
    /// A hardware scan the active map says cannot occur: demotion (design §4.7.4).
    Impossible {
        scan: u16,
        input: KeyInput,
    },
    Event(KeyInput),
}

/// The OS-visible key for a raw event (by scan, Num Lock / Pause by VK; VK fallback for scan 0).
pub fn os_key_of(raw: &KbdRaw) -> Option<Key> {
    let ext = raw.flags & llkhf::EXTENDED != 0;
    let lo = (raw.scan & 0xFF) as u16;
    if lo == 0x45 {
        if raw.vk == VK_NUMLOCK {
            return Some(Key::NumLock);
        }
        if raw.vk == VK_PAUSE {
            return Some(Key::Pause);
        }
    }
    if lo != 0 {
        let scan = if ext { 0xE000 | lo } else { lo };
        if let Some(k) = Key::from_scan(scan) {
            return Some(k);
        }
    }
    if raw.vk > 0 && raw.vk < 0xFF { Key::from_vk(raw.vk as u8) } else { None }
}

/// An event that no key made: AltGr's synthetic LCtrl (scan bit 0x200), fake shifts, VK_PACKET, vk 0xFF.
///
/// A fake shift has the extended flag, but so has the real right Shift: Windows' layouts set it for that
/// key. Only the real one is reported as VK_RSHIFT.
pub fn is_phantom(raw: &KbdRaw) -> bool {
    let ext = raw.flags & llkhf::EXTENDED != 0;
    let fake_shift = match raw.scan & 0xFF {
        0x2A => ext,
        0x36 => ext && raw.vk != VK_RSHIFT,
        _ => false,
    };
    raw.scan & 0x200 != 0 || matches!(raw.vk, 0 | 0xFF | VK_PACKET) || fake_shift
}

pub fn normalize(raw: &KbdRaw, nonce: u8, bh: &BelowHookFacts) -> Normalized {
    let marker = Marker::decode(raw.extra);
    if let Some(m) = marker
        && m.nonce == nonce
        && nonce != 0
    {
        return Normalized::OwnEcho { seq: m.seq, flags: m.flags };
    }
    if is_phantom(raw) {
        return Normalized::Phantom;
    }
    let Some(os_key) = os_key_of(raw) else {
        return Normalized::Phantom;
    };
    let input =
        KeyInput { key: bh.physical(os_key), os_key, vk: raw.vk as u8, up: raw.is_up(), t_ms: raw.t_ms };
    if marker.is_some() {
        return Normalized::OtherEcho(Some(input));
    }
    if raw.is_injected() {
        return Normalized::Foreign(KeyInput { key: os_key, ..input });
    }
    if bh.impossible.contains(os_key) {
        return Normalized::Impossible { scan: os_key.scan(), input };
    }
    Normalized::Event(input)
}

/// The keyboard map on systems that have none of their own: the program moves the keys itself, before
/// the engine sees them. Its events are the ones Windows would give with the same map.
#[derive(Default, Debug)]
pub struct Places {
    /// The hardware keys that are down, with what they went down as: a change of the settings must not
    /// leave a key down.
    held: Vec<(Key, Key, Key)>,
}

impl Places {
    /// One event of a hardware key; `None` if nothing happens. A key that is down and goes down again
    /// is autorepeat.
    pub fn input(&mut self, hw: Key, up: bool, t_ms: u64, map: &BelowHookFacts) -> Option<KeyInput> {
        let at = self.held.iter().position(|h| h.0 == hw);
        let (key, os_key) = match at {
            Some(i) => (self.held[i].1, self.held[i].2),
            None if map.disabled.contains(hw) => return None,
            None => {
                let os_key = map.os_key(hw);
                (map.physical(os_key), os_key)
            }
        };
        if let (true, Some(i)) = (up, at) {
            self.held.remove(i);
        }
        // Several keys can be the same one. It is down as long as any of them is.
        let shared = self.held.iter().any(|h| h.0 != hw && h.2 == os_key);
        if !up && at.is_none() {
            self.held.push((hw, key, os_key));
        }
        let news = !shared || (!up && at.is_some());
        news.then(|| KeyInput { key, os_key, vk: os_key.vk(), up, t_ms })
    }

    /// The hardware keys that are down.
    pub fn held(&self) -> impl Iterator<Item = Key> + '_ {
        self.held.iter().map(|h| h.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marker::{Marker, flags};

    fn raw(vk: u32, scan: u32, f: u32) -> KbdRaw {
        KbdRaw { vk, scan, flags: f, extra: 0, t_ms: 0 }
    }

    fn default_map() -> BelowHookFacts {
        let mut bh = BelowHookFacts::identity();
        // Left Cmd (E0 5B) -> Right Ctrl (E0 1D)
        bh.premap[Key::ControlRight.index()] = Key::MetaLeft.0;
        bh.os_of[Key::MetaLeft.index()] = Key::ControlRight.0;
        bh.impossible.insert(Key::MetaLeft);
        bh
    }

    #[test]
    fn premap_left_cmd() {
        let bh = default_map();
        match normalize(&raw(0xA3, 0x1D, llkhf::EXTENDED), 5, &bh) {
            Normalized::Event(i) => {
                assert_eq!(i.key, Key::MetaLeft);
                assert_eq!(i.os_key, Key::ControlRight);
            }
            other => panic!("{other:?}"),
        }
        match normalize(&raw(0xA2, 0x1D, 0), 5, &bh) {
            Normalized::Event(i) => assert_eq!(i.key, Key::ControlLeft),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn impossible_scan_demotes() {
        let bh = default_map();
        assert!(matches!(
            normalize(&raw(0x5B, 0x5B, llkhf::EXTENDED), 5, &bh),
            Normalized::Impossible { .. }
        ));
        // ... but an injected LWin is someone else's and passes.
        assert!(matches!(
            normalize(&raw(0x5B, 0x5B, llkhf::EXTENDED | llkhf::INJECTED), 5, &bh),
            Normalized::Foreign(_)
        ));
    }

    #[test]
    fn own_echo_and_phantoms() {
        let bh = BelowHookFacts::identity();
        let mut r = raw(0x41, 0x1E, llkhf::INJECTED);
        r.extra = Marker { flags: flags::REINJECT, nonce: 9, seq: 77 }.encode();
        assert_eq!(normalize(&r, 9, &bh), Normalized::OwnEcho { seq: 77, flags: flags::REINJECT });
        assert!(matches!(normalize(&r, 8, &bh), Normalized::OtherEcho(_)));
        assert_eq!(normalize(&raw(0xA2, 0x21D, 0), 9, &bh), Normalized::Phantom);
        assert_eq!(normalize(&raw(0xA0, 0x2A, llkhf::EXTENDED), 9, &bh), Normalized::Phantom);
        assert_eq!(normalize(&raw(0xE7, 0, llkhf::INJECTED), 9, &bh), Normalized::Phantom);
    }

    /// Every key that Windows can report is that key. The right Shift comes with the extended flag, and
    /// was once taken for a fake one.
    #[test]
    fn every_key_is_understood_as_windows_reports_it() {
        let bh = BelowHookFacts::identity();
        for k in Key::all().filter(|k| k.scan() != 0) {
            let ext = if k.hook_extended() { llkhf::EXTENDED } else { 0 };
            for up in [0, llkhf::UP] {
                match normalize(&raw(k.vk() as u32, (k.scan() & 0xFF) as u32, ext | up), 9, &bh) {
                    Normalized::Event(i) => assert_eq!((i.key, i.up), (k, up != 0), "{}", k.code()),
                    other => panic!("{}: {other:?}", k.code()),
                }
            }
        }
        for fake in [raw(0xFF, 0x36, llkhf::EXTENDED), raw(0xA0, 0x36, llkhf::EXTENDED), raw(0xA1, 0x236, 0)]
        {
            assert_eq!(normalize(&fake, 9, &bh), Normalized::Phantom, "{fake:?}");
        }
    }

    #[test]
    fn numlock_vs_pause() {
        let bh = BelowHookFacts::identity();
        match normalize(&raw(0x90, 0x45, llkhf::EXTENDED), 1, &bh) {
            Normalized::Event(i) => assert_eq!(i.key, Key::NumLock),
            o => panic!("{o:?}"),
        }
        match normalize(&raw(0x13, 0x45, 0), 1, &bh) {
            Normalized::Event(i) => assert_eq!(i.key, Key::Pause),
            o => panic!("{o:?}"),
        }
    }

    // ---- Places ----

    fn seen(p: &mut Places, k: Key, up: bool, bh: &BelowHookFacts) -> Option<(Key, Key, bool)> {
        p.input(k, up, 7, bh).map(|i| {
            assert_eq!((i.vk, i.t_ms), (i.os_key.vk(), 7));
            (i.key, i.os_key, i.up)
        })
    }

    /// Without a keyboard map of the system, the program sees the same events as with one.
    #[test]
    fn a_key_in_another_place_looks_as_if_the_system_had_moved_it() {
        let (bh, mut p) = (default_map(), Places::default());
        assert_eq!(seen(&mut p, Key::MetaLeft, false, &bh), Some((Key::MetaLeft, Key::ControlRight, false)));
        assert_eq!(seen(&mut p, Key::KeyC, false, &bh), Some((Key::KeyC, Key::KeyC, false)));
        assert_eq!(seen(&mut p, Key::KeyC, false, &bh), Some((Key::KeyC, Key::KeyC, false)), "autorepeat");
        assert_eq!(seen(&mut p, Key::KeyC, true, &bh), Some((Key::KeyC, Key::KeyC, true)));
        assert_eq!(seen(&mut p, Key::MetaLeft, true, &bh), Some((Key::MetaLeft, Key::ControlRight, true)));
    }

    #[test]
    fn a_key_that_is_switched_off_does_nothing() {
        let (mut bh, mut p) = (default_map(), Places::default());
        bh.disabled.insert(Key::CapsLock);
        assert_eq!(seen(&mut p, Key::CapsLock, false, &bh), None);
        assert_eq!(seen(&mut p, Key::CapsLock, true, &bh), None);
    }

    /// Else the old key would stay down for ever.
    #[test]
    fn a_key_goes_up_as_what_it_went_down_even_if_the_settings_changed() {
        let (bh, mut p) = (default_map(), Places::default());
        seen(&mut p, Key::MetaLeft, false, &bh);
        let mut new = BelowHookFacts::identity();
        new.disabled.insert(Key::MetaLeft);
        assert_eq!(seen(&mut p, Key::MetaLeft, true, &new), Some((Key::MetaLeft, Key::ControlRight, true)));
        assert_eq!(seen(&mut p, Key::MetaLeft, false, &new), None, "from now on it is off");
    }

    /// Both Cmd keys are Right Ctrl: it goes down with the first and up with the last.
    #[test]
    fn two_keys_that_are_the_same_key() {
        let (mut bh, mut p) = (default_map(), Places::default());
        bh.os_of[Key::MetaRight.index()] = Key::ControlRight.0;
        let ctrl = |up| Some((Key::MetaLeft, Key::ControlRight, up));
        assert_eq!(seen(&mut p, Key::MetaLeft, false, &bh), ctrl(false));
        assert_eq!(seen(&mut p, Key::MetaRight, false, &bh), None);
        assert_eq!(seen(&mut p, Key::MetaLeft, true, &bh), None);
        assert_eq!(seen(&mut p, Key::MetaRight, true, &bh), ctrl(true));
        assert_eq!(p.held().count(), 0);
    }

    /// Pressed before the program began to look.
    #[test]
    fn an_unknown_key_goes_up_as_what_it_is_now() {
        let (bh, mut p) = (default_map(), Places::default());
        assert_eq!(seen(&mut p, Key::MetaLeft, true, &bh), Some((Key::MetaLeft, Key::ControlRight, true)));
    }
}
