//! Recording a shortcut: turns the keys the user presses into a chord. Taking the keys from the keyboard
//! is each system's own part.

use samehands_core::config::KeyboardProfile;
use samehands_core::role::{RoleSide, SideReq};
use samehands_core::{Convention, Key, KeyClass, RoleSet, Trigger, TriggerKey};
use std::time::Duration;

/// Give up when no key comes for this long.
pub const IDLE: Duration = Duration::from_secs(10);
/// After the chord, keep taking keys until all are up, but no longer than this.
pub const LINGER: Duration = Duration::from_secs(2);

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Recorded {
    /// These modifiers are held; no key yet.
    Holding(RoleSet),
    /// The keys by their parts. Whose shortcuts they are is for the window to say (`convention`).
    Chord(Trigger),
    /// Esc, or nothing was pressed for a while.
    Cancelled,
}

/// Turns key events into a chord. Pure.
pub struct Recorder {
    keyboard: KeyboardProfile,
    held: Vec<Key>,
    done: bool,
}

impl Recorder {
    pub fn new(keyboard: KeyboardProfile) -> Recorder {
        Recorder { keyboard, held: Vec::new(), done: false }
    }

    /// Feed one event of a physical key. `Some` when there is something to show.
    pub fn event(&mut self, key: Key, up: bool) -> Option<Recorded> {
        if up {
            self.held.retain(|k| *k != key);
            return (!self.done).then(|| Recorded::Holding(self.roles()));
        }
        if self.held.contains(&key) {
            return None; // autorepeat
        }
        self.held.push(key);
        if self.done {
            return None;
        }
        if self.role(key).is_some() || matches!(key.class(), KeyClass::Modifier | KeyClass::Lock) {
            // Num Lock is the Apple keypad's "clear": a key like any other.
            if key != Key::NumLock || self.role(key).is_some() {
                return Some(Recorded::Holding(self.roles()));
            }
        }
        self.done = true;
        let roles = self.roles();
        let both_shifts = [Key::ShiftLeft, Key::ShiftRight].iter().all(|k| self.held.contains(k));
        if key == Key::Escape && (roles.is_empty() || both_shifts) {
            return Some(Recorded::Cancelled);
        }
        Some(Recorded::Chord(Trigger {
            convention: Convention::Mac,
            roles,
            sides: SideReq::ANY,
            key: TriggerKey::Key(key),
        }))
    }

    /// The chord is complete, or there will be none.
    pub fn is_done(&self) -> bool {
        self.done
    }

    /// Nothing more to take from the keyboard.
    pub fn finished(&self) -> bool {
        self.done && self.held.is_empty()
    }

    /// Nobody pressed anything for too long.
    pub fn give_up(&mut self) -> Recorded {
        self.done = true;
        Recorded::Cancelled
    }

    pub fn holds(&self, key: Key) -> bool {
        self.held.contains(&key)
    }

    pub fn holds_nothing(&self) -> bool {
        self.held.is_empty()
    }

    fn role(&self, k: Key) -> Option<RoleSide> {
        self.keyboard.role_of(k)
    }

    fn roles(&self) -> RoleSet {
        self.held.iter().filter_map(|k| self.role(*k)).fold(RoleSet::EMPTY, |s, r| s.with(r.role()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_config::labels::user_chord;
    use samehands_config::shortcuts::library;
    use samehands_core::Os;

    fn recorder(text: &str) -> Recorder {
        Recorder::new(library(text, Os::Windows).keyboard)
    }

    fn press(r: &mut Recorder, keys: &[Key]) -> Option<Recorded> {
        keys.iter().map(|k| r.event(*k, false)).last().flatten()
    }

    fn chord(r: &mut Recorder, keys: &[Key]) -> String {
        match press(r, keys) {
            Some(Recorded::Chord(t)) => user_chord(&t),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn shift_cmd_4_is_recorded() {
        let mut r = recorder("");
        assert_eq!(chord(&mut r, &[Key::MetaLeft, Key::ShiftLeft, Key::Digit4]), "⇧⌘4");
        assert!(!r.finished());
        for k in [Key::Digit4, Key::MetaLeft, Key::ShiftLeft] {
            assert_eq!(r.event(k, true), None);
        }
        assert!(r.finished());
    }

    #[test]
    fn the_windows_key_is_the_one_in_the_settings() {
        assert_eq!(chord(&mut recorder(""), &[Key::MetaRight, Key::KeyE]), "Win+E");
        let caps = "version = 1\n[keyboard.apple]\nwindows_key = \"CapsLock\"\n";
        assert_eq!(chord(&mut recorder(caps), &[Key::CapsLock, Key::KeyE]), "Win+E");
        assert_eq!(chord(&mut recorder(caps), &[Key::MetaRight, Key::KeyE]), "⌘E");
    }

    #[test]
    fn escape_cancels_but_cmd_escape_records() {
        assert_eq!(press(&mut recorder(""), &[Key::Escape]), Some(Recorded::Cancelled));
        assert_eq!(chord(&mut recorder(""), &[Key::MetaLeft, Key::Escape]), "⌘ esc");
        // The emergency keys never become a shortcut.
        let panic = [Key::ShiftLeft, Key::ShiftRight, Key::Escape];
        assert_eq!(press(&mut recorder(""), &panic), Some(Recorded::Cancelled));
    }

    #[test]
    fn a_lone_modifier_keeps_waiting() {
        let mut r = recorder("");
        assert!(matches!(r.event(Key::AltLeft, false), Some(Recorded::Holding(s)) if !s.is_empty()));
        assert_eq!(r.event(Key::AltLeft, true), Some(Recorded::Holding(RoleSet::EMPTY)));
        assert_eq!(press(&mut r, &[Key::CapsLock]), Some(Recorded::Holding(RoleSet::EMPTY)));
        assert_eq!(chord(&mut r, &[Key::F16]), "F16");
    }

    #[test]
    fn autorepeat_and_keys_after_the_chord_change_nothing() {
        let mut r = recorder("");
        press(&mut r, &[Key::MetaLeft]);
        assert_eq!(r.event(Key::MetaLeft, false), None);
        assert_eq!(chord(&mut r, &[Key::KeyK]), "⌘K");
        assert_eq!(press(&mut r, &[Key::KeyK, Key::KeyJ]), None);
    }
}
