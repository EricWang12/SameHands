//! OS-level modifiers (what the host sees): Ctrl, Shift, Alt, Win, each with a side.
//! Bit layout follows the USB HID modifier byte: LCtrl, LShift, LAlt, LGui, RCtrl, RShift, RAlt, RGui.

use crate::chord::Os;
use crate::key::Key;
use crate::role::Side;
use core::fmt;

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum ModClass {
    Ctrl = 0,
    Shift = 1,
    Alt = 2,
    Win = 3,
}

impl ModClass {
    pub const ALL: [ModClass; 4] = [ModClass::Ctrl, ModClass::Shift, ModClass::Alt, ModClass::Win];

    #[inline]
    pub const fn class_bit(self) -> u8 {
        1 << (self as u8)
    }
    /// HID bits of both sides of this class.
    #[inline]
    pub const fn both(self) -> u8 {
        (1 << (self as u8)) | (1 << (self as u8 + 4))
    }
    #[inline]
    pub const fn bit(self, side: Side) -> u8 {
        match side {
            Side::Left => 1 << (self as u8),
            Side::Right => 1 << (self as u8 + 4),
        }
    }
    pub const fn key(self, side: Side) -> Key {
        match (self, side) {
            (ModClass::Ctrl, Side::Left) => Key::ControlLeft,
            (ModClass::Ctrl, Side::Right) => Key::ControlRight,
            (ModClass::Shift, Side::Left) => Key::ShiftLeft,
            (ModClass::Shift, Side::Right) => Key::ShiftRight,
            (ModClass::Alt, Side::Left) => Key::AltLeft,
            (ModClass::Alt, Side::Right) => Key::AltRight,
            (ModClass::Win, Side::Left) => Key::MetaLeft,
            (ModClass::Win, Side::Right) => Key::MetaRight,
        }
    }
    /// How this class is spelled in the chords of `os` (the class of the Windows key is Command on a
    /// Mac and Super on Linux).
    pub const fn name_on(self, os: Os) -> &'static str {
        match (self, os) {
            (ModClass::Ctrl, _) => "ctrl",
            (ModClass::Shift, _) => "shift",
            (ModClass::Alt, Os::Macos) => "opt",
            (ModClass::Alt, _) => "alt",
            (ModClass::Win, Os::Macos) => "cmd",
            (ModClass::Win, Os::Windows) => "win",
            (ModClass::Win, Os::Linux) => "super",
        }
    }
    /// The order in which `os` writes them.
    pub const fn order(os: Os) -> [ModClass; 4] {
        match os {
            Os::Macos => [ModClass::Ctrl, ModClass::Alt, ModClass::Shift, ModClass::Win],
            _ => [ModClass::Win, ModClass::Ctrl, ModClass::Alt, ModClass::Shift],
        }
    }
}

/// The OS modifier a key produces, if it is a modifier key.
#[inline]
pub fn mod_of_key(k: Key) -> Option<(ModClass, Side)> {
    Some(match k {
        Key::ControlLeft => (ModClass::Ctrl, Side::Left),
        Key::ControlRight => (ModClass::Ctrl, Side::Right),
        Key::ShiftLeft => (ModClass::Shift, Side::Left),
        Key::ShiftRight => (ModClass::Shift, Side::Right),
        Key::AltLeft => (ModClass::Alt, Side::Left),
        Key::AltRight => (ModClass::Alt, Side::Right),
        Key::MetaLeft => (ModClass::Win, Side::Left),
        Key::MetaRight => (ModClass::Win, Side::Right),
        _ => return None,
    })
}

/// A set of sided OS modifiers in HID layout.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Mods(pub u8);

impl Mods {
    pub const NONE: Mods = Mods(0);
    #[inline]
    pub fn has_class(self, c: ModClass) -> bool {
        self.0 & c.both() != 0
    }
    #[inline]
    pub fn has_key(self, k: Key) -> bool {
        match mod_of_key(k) {
            Some((c, s)) => self.0 & c.bit(s) != 0,
            None => false,
        }
    }
    pub fn keys(self) -> impl Iterator<Item = Key> {
        const ORDER: [Key; 8] = [
            Key::ControlLeft,
            Key::ShiftLeft,
            Key::AltLeft,
            Key::MetaLeft,
            Key::ControlRight,
            Key::ShiftRight,
            Key::AltRight,
            Key::MetaRight,
        ];
        (0..8).filter(move |i| self.0 & (1 << i) != 0).map(|i| ORDER[i])
    }
    pub fn add_key(&mut self, k: Key) {
        if let Some((c, s)) = mod_of_key(k) {
            self.0 |= c.bit(s);
        }
    }
}

impl fmt::Debug for Mods {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.keys()).finish()
    }
}

/// An output modifier requirement: a set of classes, each either side-agnostic or sided.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct OutMods {
    /// Class bits (`ModClass::class_bit`).
    pub classes: u8,
    /// For sided requirements: the exact HID bits; a class with no bit here accepts either side.
    pub sided: u8,
}

impl OutMods {
    pub const NONE: OutMods = OutMods { classes: 0, sided: 0 };

    pub fn with(mut self, c: ModClass, side: Option<Side>) -> OutMods {
        self.classes |= c.class_bit();
        if let Some(s) = side {
            self.sided |= c.bit(s);
        }
        self
    }
    #[inline]
    pub fn has(self, c: ModClass) -> bool {
        self.classes & c.class_bit() != 0
    }
    pub fn is_empty(self) -> bool {
        self.classes == 0
    }
    /// The same modifiers on `host`, if chords of `os` with them mean the same there. Desktops give the
    /// Windows key meanings of their own, and the Mac has its own shortcuts throughout.
    pub fn on(self, os: Os, host: Os) -> Option<OutMods> {
        (os == host || (os.twin() == Some(host) && !self.has(ModClass::Win))).then_some(self)
    }
    /// With the class of `k`, if that is a modifier key: for a chord that is one such key alone.
    pub fn and_key(self, k: Key) -> OutMods {
        mod_of_key(k).map_or(self, |(c, _)| self.with(c, None))
    }
    pub fn union(self, o: OutMods) -> OutMods {
        OutMods { classes: self.classes | o.classes, sided: self.sided | o.sided }
    }
    /// Does this requirement accept the OS-visible key `k` (a modifier key)?
    pub fn accepts_key(self, k: Key) -> bool {
        match mod_of_key(k) {
            Some((c, s)) => self.has(c) && (self.sided & c.both() == 0 || self.sided & c.bit(s) != 0),
            None => false,
        }
    }
    /// Is class `c` satisfied by the visible mods?
    pub fn class_satisfied(self, c: ModClass, visible: Mods) -> bool {
        let want = self.sided & c.both();
        if want == 0 { visible.0 & c.both() != 0 } else { visible.0 & want == want }
    }
    /// The keys to press for class `c` when it is missing (left by default).
    pub fn keys_to_press(self, c: ModClass, visible: Mods) -> impl Iterator<Item = Key> {
        let want = self.sided & c.both();
        let bits = if want == 0 { c.bit(Side::Left) } else { want & !visible.0 };
        Mods(bits).keys()
    }
    /// The front of a chord as `os` spells it: "win+ctrl+", "ctrl+opt+shift+cmd+".
    pub fn spelled(self, os: Os) -> String {
        let mut s = String::new();
        for c in ModClass::order(os) {
            if self.has(c) {
                let side = self.sided & c.both();
                if side == c.bit(Side::Left) {
                    s.push('l');
                } else if side == c.bit(Side::Right) {
                    s.push('r');
                }
                s.push_str(c.name_on(os));
                s.push('+');
            }
        }
        s
    }
}

impl fmt::Debug for OutMods {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.spelled(Os::Windows);
        f.write_str(s.trim_end_matches('+'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_sided_and_unsided() {
        let any_ctrl = OutMods::NONE.with(ModClass::Ctrl, None);
        assert!(any_ctrl.accepts_key(Key::ControlRight));
        assert!(any_ctrl.accepts_key(Key::ControlLeft));
        assert!(!any_ctrl.accepts_key(Key::ShiftLeft));
        let lctrl = OutMods::NONE.with(ModClass::Ctrl, Some(Side::Left));
        assert!(!lctrl.accepts_key(Key::ControlRight));
        assert!(lctrl.accepts_key(Key::ControlLeft));
    }

    #[test]
    fn class_satisfied() {
        let m = OutMods::NONE.with(ModClass::Ctrl, None);
        assert!(m.class_satisfied(ModClass::Ctrl, Mods(ModClass::Ctrl.bit(Side::Right))));
        assert!(!m.class_satisfied(ModClass::Ctrl, Mods::NONE));
    }
}
