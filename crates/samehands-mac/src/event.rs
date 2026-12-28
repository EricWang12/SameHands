//! What a Mac says about a key, and in every key event about the keys that are held. Pure.

use samehands_core::{Key, KeyClass, KeySet};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// The key went down, or repeats.
    Down,
    Up,
    /// A modifier went down or came up; the flags say which.
    Flags,
}

/// A key event of a keyboard, as the Mac tells it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Raw {
    pub code: u16,
    pub kind: Kind,
    pub flags: u64,
    pub t_ms: u64,
}

impl Raw {
    /// Whether the key is down now, as far as its own event says.
    pub fn is_down(&self) -> bool {
        let says = match (self.kind, Key::from_kvk(self.code)) {
            (Kind::Down, _) => return true,
            (Kind::Up, _) | (Kind::Flags, None) => return false,
            (Kind::Flags, Some(Key::CapsLock)) => CAPS_LOCK,
            (Kind::Flags, Some(key)) => of_modifier(key).unwrap_or(0),
        };
        // The part that tells it from the other one of its kind, if there is such a part.
        let own = says & SIDES;
        self.flags & if own != 0 && self.flags & SIDES != 0 { own } else { says } != 0
    }
}

pub const CAPS_LOCK: u64 = 0x01_0000;
pub const SHIFT: u64 = 0x02_0000;
pub const CONTROL: u64 = 0x04_0000;
pub const OPTION: u64 = 0x08_0000;
pub const COMMAND: u64 = 0x10_0000;
/// The key is on the keypad, or an arrow.
pub const KEYPAD: u64 = 0x20_0000;
/// Fn is held, or the key is one that small keyboards only have together with it.
pub const FN: u64 = 0x80_0000;
/// Every event of a keyboard has this one.
pub const ALWAYS: u64 = 0x100;

/// Which of two equal modifiers it is. Not every program that sends keys says so.
pub const SIDES: u64 = 0x207F;
pub const MODIFIERS: u64 = SHIFT | CONTROL | OPTION | COMMAND | SIDES;

/// The modifiers there are two of, and what each of them says while it is down.
const PAIRS: [(Key, u64); 8] = [
    (Key::ControlLeft, CONTROL | 0x0001),
    (Key::ShiftLeft, SHIFT | 0x0002),
    (Key::ShiftRight, SHIFT | 0x0004),
    (Key::MetaLeft, COMMAND | 0x0008),
    (Key::MetaRight, COMMAND | 0x0010),
    (Key::AltLeft, OPTION | 0x0020),
    (Key::AltRight, OPTION | 0x0040),
    (Key::ControlRight, CONTROL | 0x2000),
];

/// What a modifier says while it is down; `None` for other keys.
pub fn of_modifier(key: Key) -> Option<u64> {
    if key == Key::Fn {
        return Some(FN);
    }
    PAIRS.iter().find(|(k, _)| *k == key).map(|(_, f)| *f)
}

/// What a key says about itself, whatever is held.
pub fn of_key(key: Key) -> u64 {
    match key {
        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => FN | KEYPAD,
        Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::Delete | Key::Insert => FN,
        _ if key.class() == KeyClass::Function => FN,
        _ if key.class() == KeyClass::Numpad || key == Key::NumLock => KEYPAD,
        _ => 0,
    }
}

/// Whether both say that the same modifiers are held. `event` may leave out which of two equal ones.
pub fn same_modifiers(flags: u64, event: u64) -> bool {
    let silent = event & SIDES == 0 && event & MODIFIERS != 0;
    (flags ^ event) & if silent { MODIFIERS & !SIDES } else { MODIFIERS } == 0
}

/// The modifiers of the keyboard that are down.
#[derive(Default)]
pub struct Held(KeySet);

impl Held {
    /// Whether the key of the event `raw` came up.
    pub fn came_up(&self, key: Key, raw: &Raw) -> bool {
        match raw.kind {
            Kind::Down => false,
            Kind::Up => true,
            Kind::Flags => {
                let all = of_modifier(key).unwrap_or(0);
                let (side, either) = (all & SIDES, all & !SIDES);
                match raw.flags & SIDES {
                    // Nothing says which of two it is. So it is the one of the event, and it does not repeat.
                    0 if raw.flags & either != 0 => self.0.contains(key),
                    _ => raw.flags & side == 0,
                }
            }
        }
    }

    pub fn note(&mut self, key: Key, up: bool) {
        if of_modifier(key).is_none() {
            return;
        }
        if up {
            self.0.remove(key)
        } else {
            self.0.insert(key)
        };
    }

    /// Modifiers that went down or came up without a word, and whether they came up: while a password was
    /// typed, or when the Mac did not wait for us. `key`: the one that the event is about.
    pub fn missed(&self, raw: &Raw, key: Option<Key>) -> Vec<(Key, bool)> {
        let others = PAIRS.iter().filter(|(m, _)| raw.kind != Kind::Flags || Some(*m) != key);
        let changed = others.filter_map(|(m, all)| {
            let before = self.0.contains(*m);
            let now = match raw.flags & SIDES {
                0 => before && raw.flags & all != 0,
                sides => sides & all != 0,
            };
            (now != before).then_some((*m, !now))
        });
        changed.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pretend::Keyboard;

    #[test]
    fn an_event_says_whether_its_key_is_down() {
        for silent in [false, true] {
            let mut k = Keyboard { silent, ..Keyboard::default() };
            let mut down = |keys: &str| k.press(keys).iter().map(Raw::is_down).collect::<Vec<_>>();
            assert_eq!(down("+KeyA *KeyA -KeyA"), [true, true, false]);
            assert_eq!(down("+MetaLeft +ShiftRight -MetaLeft -ShiftRight"), [true, true, false, false]);
            assert_eq!(down("+ControlLeft +Fn -Fn -ControlLeft"), [true, true, false, false]);
        }
        let mut k = Keyboard::default();
        let last = k.press("+ShiftLeft +ShiftRight -ShiftLeft").pop().unwrap();
        assert!(!last.is_down(), "the other Shift key is another key");
        let caps = |flags| Raw { code: 0x39, kind: Kind::Flags, flags, t_ms: 0 }.is_down();
        assert!(caps(CAPS_LOCK) && !caps(0));
    }
}
