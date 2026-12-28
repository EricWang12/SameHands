//! A keyboard that does not exist, for tests: those of this crate, and `samehandsd --self-test` on a Mac.

use crate::event::{self, Kind, Raw};
use crate::translate::Out;
use samehands_core::{Key, KeySet};

#[derive(Default)]
pub struct Keyboard {
    pub held: KeySet,
    pub caps: bool,
    /// It does not say which of two equal modifiers is held.
    pub silent: bool,
    pub t_ms: u64,
}

impl Keyboard {
    /// `+KeyC` goes down, `-KeyC` comes up, `*KeyC` repeats.
    pub fn press(&mut self, keys: &str) -> Vec<Raw> {
        keys.split_whitespace().filter_map(|k| self.event(k)).collect()
    }

    fn event(&mut self, text: &str) -> Option<Raw> {
        let (sign, name) = text.split_at(1);
        let key = Key::from_name(name)?;
        match sign {
            "+" => drop(self.held.insert(key)),
            "-" => drop(self.held.remove(key)),
            _ => {}
        }
        let kind = match (event::of_modifier(key), sign) {
            (Some(_), _) => Kind::Flags,
            (None, "-") => Kind::Up,
            (None, _) => Kind::Down,
        };
        self.t_ms += 10;
        Some(Raw { code: key.kvk()?, kind, flags: self.flags(key), t_ms: self.t_ms })
    }

    fn flags(&self, key: Key) -> u64 {
        let held = self.held.iter().filter_map(event::of_modifier).fold(0, |a, b| a | b);
        let held = if self.silent { held & !event::SIDES } else { held };
        let caps = if self.caps { event::CAPS_LOCK } else { 0 };
        held | caps | event::of_key(key) | event::ALWAYS
    }
}

/// What comes of it, in words. `same` is the event itself; otherwise it is the key with what is held:
/// `+KeyC/cmd`.
pub fn told(out: &[Out]) -> String {
    const NAMES: [(u64, &str); 7] = [
        (event::CAPS_LOCK, "caps"),
        (event::CONTROL, "ctrl"),
        (event::OPTION, "opt"),
        (event::SHIFT, "shift"),
        (event::COMMAND, "cmd"),
        (event::FN, "fn"),
        (event::KEYPAD, "pad"),
    ];
    let text = |o: &Out| match o {
        Out::Same => "same".to_string(),
        Out::Key { code, down, flags, .. } => {
            let key = Key::from_kvk(*code).map_or(format!("{code:#x}"), |k| k.code().to_string());
            let held: Vec<_> = NAMES.iter().filter(|(bit, _)| flags & bit != 0).map(|n| n.1).collect();
            format!("{}{key}/{}", if *down { "+" } else { "-" }, held.join("+"))
        }
        other => format!("{other:?}"),
    };
    out.iter().map(text).collect::<Vec<_>>().join(" ")
}
