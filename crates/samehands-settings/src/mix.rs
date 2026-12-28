//! Which keyboard, which habits, which computer. Pictures and words of the setup page come from this
//! description, so that another direction (Windows habits on a Mac) needs no new page.

use samehands_config::edit::{Layout, RIGHT_KEYS, Sides};
use samehands_config::shortcuts::Library;
use samehands_core::config::RIGHT_CTRL_SPARE;
use samehands_core::{Convention, Key, Os, Role};
use samehands_host::switch::translates;

use crate::words::Words;

/// What is printed on the keys the user has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Keyboard {
    Mac,
    Windows,
}

/// A key of the row with the space bar.
pub struct BottomKey {
    pub key: Key,
    /// Width in the picture of the whole keyboard; a letter key is 1 and the row 15.
    pub small: f32,
    /// Width where only this row is shown.
    pub large: f32,
}

const fn bottom(key: Key, small: f32, large: f32) -> BottomKey {
    BottomKey { key, small, large }
}

const MAC_ROW: [BottomKey; 7] = [
    bottom(Key::ControlLeft, 1.5, 1.15),
    bottom(Key::AltLeft, 1.5, 1.0),
    bottom(Key::MetaLeft, 1.75, 1.2),
    bottom(Key::Space, 5.5, 4.0),
    bottom(Key::MetaRight, 1.75, 1.2),
    bottom(Key::AltRight, 1.5, 1.0),
    bottom(Key::ControlRight, 1.5, 1.15),
];
const WINDOWS_ROW: [BottomKey; 7] = [
    bottom(Key::ControlLeft, 2.0, 1.35),
    bottom(Key::MetaLeft, 1.5, 1.05),
    bottom(Key::AltLeft, 1.5, 1.05),
    bottom(Key::Space, 5.0, 3.8),
    bottom(Key::AltRight, 1.5, 1.05),
    bottom(Key::MetaRight, 1.5, 1.05),
    bottom(Key::ControlRight, 2.0, 1.35),
];

impl Keyboard {
    /// The one these shortcuts are made for.
    pub fn of(habits: Convention) -> Keyboard {
        match habits {
            Convention::Mac => Keyboard::Mac,
            Convention::Win => Keyboard::Windows,
        }
    }

    /// Its name in the settings file.
    pub fn id(self) -> &'static str {
        match self {
            Keyboard::Mac => "apple",
            Keyboard::Windows => "pc",
        }
    }

    pub fn bottom_row(self) -> &'static [BottomKey; 7] {
        match self {
            Keyboard::Mac => &MAC_ROW,
            Keyboard::Windows => &WINDOWS_ROW,
        }
    }

    /// The keyboard's own print.
    pub fn print(self, key: Key) -> Print {
        let (mac, windows) = match key {
            Key::ControlLeft | Key::ControlRight => ("⌃", "Ctrl"),
            Key::AltLeft | Key::AltRight => ("⌥", "Alt"),
            Key::MetaLeft | Key::MetaRight if self == Keyboard::Windows => return Print::Panes,
            Key::MetaLeft | Key::MetaRight => ("⌘", ""),
            Key::CapsLock => ("⇪", "Caps"),
            _ => ("", ""),
        };
        Print::Text(if self == Keyboard::Mac { mac } else { windows })
    }

    /// "Alt", "the Windows key": a key within a sentence, where its side does not matter.
    fn mention(self, key: Key) -> &'static str {
        match self.print(key) {
            Print::Text(t) => t,
            Print::Panes => "the Windows key",
        }
    }

    /// A key nobody changed.
    pub fn plain(self, key: Key) -> Face {
        Face { look: Look::Own, print: self.print(key) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Print {
    Text(&'static str),
    /// The four panes of the Windows key.
    Panes,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    /// A key like any other.
    Own,
    /// It has a part in the shortcuts, its own or that of another key.
    Shortcuts,
    /// It belongs to the computer, and its own print does not say so.
    System,
}

/// How a key looks in the pictures.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Face {
    pub look: Look,
    pub print: Print,
}

/// What a key does with the settings in force.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    /// This part in the user's shortcuts.
    Role(Role),
    /// Being this key of the computer: itself or another.
    Key(Key),
}

impl Part {
    pub fn of(lib: &Library, key: Key) -> Part {
        match (lib.role_of(key), lib.map.produces(key)) {
            (Some(role), _) => Part::Role(role),
            // The spare scan stands for the Right Ctrl that the engine presses.
            (None, Some(k)) if k != RIGHT_CTRL_SPARE => Part::Key(k),
            _ => Part::Key(key),
        }
    }

    /// What a key of a Mac keyboard's bottom row would do if the user chose `sides`.
    pub fn with(key: Key, sides: Sides, windows_keys: &[Key]) -> Part {
        if windows_keys.contains(&key) {
            Part::Role(Role::Win)
        } else if sides == Sides::LeftOnly && RIGHT_KEYS.contains(&key) {
            Part::Key(key)
        } else {
            Part::Role(Role::Cmd)
        }
    }
}

fn is_left(key: Key) -> bool {
    matches!(key, Key::ControlLeft | Key::AltLeft | Key::MetaLeft)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Mix {
    pub keyboard: Keyboard,
    /// The shortcuts the user is used to.
    pub habits: Convention,
    pub computer: Os,
}

impl Mix {
    pub fn of(lib: &Library) -> Mix {
        let mac = lib.keyboard.id == Keyboard::Mac.id();
        let keyboard = if mac { Keyboard::Mac } else { Keyboard::Windows };
        Mix { keyboard, habits: lib.habits, computer: lib.host }
    }

    /// The shortcuts are those of another system, so there is a list of them.
    pub fn translates(self) -> bool {
        translates(self.habits, self.computer)
    }

    fn translates_from(self, habits: Convention) -> bool {
        self.habits == habits && self.translates()
    }

    /// Terminals need a list of their own: ⌘C has to copy there, and ⌃C goes on stopping programs.
    pub fn has_terminals(self) -> bool {
        self.translates_from(Convention::Mac)
    }

    /// One of the user's keys can stay the computer's own, which Mac shortcuts know nothing of.
    pub fn has_system_key(self) -> bool {
        self.translates_from(Convention::Mac)
    }

    /// What the Windows key does on a computer that has none is a part of the user's shortcuts.
    fn has_their_windows_key(self) -> bool {
        self.translates_from(Convention::Win)
    }

    /// The keyboard was made for other shortcuts, so there are two places for ⌘ (or the Windows key).
    pub fn has_layouts(self) -> bool {
        self.keyboard != Keyboard::of(self.habits)
    }

    /// The key that has another place in each layout.
    pub fn layout_key(self) -> &'static str {
        match self.habits {
            Convention::Mac => "Command key",
            Convention::Win => "Windows key",
        }
    }

    pub fn layout_name(self, layout: Layout) -> String {
        let from = if layout == Layout::Copied { Keyboard::of(self.habits) } else { self.keyboard };
        format!("{} layout", if from == Keyboard::Mac { "Mac" } else { "Windows" })
    }

    /// "Alt is ⌘, the Windows key is ⌥".
    pub fn layout_text(self, layout: Layout) -> String {
        let is = |part: Key| {
            let mut row = self.keyboard.bottom_row().iter().map(|k| k.key);
            let key = row.find(|k| self.stands_for(*k, layout) == part).unwrap_or(part);
            format!("{} is {}", self.keyboard.mention(key), Keyboard::of(self.habits).mention(part))
        };
        let text = format!("{}, {}", is(Key::MetaLeft), is(Key::AltLeft));
        text.strip_prefix("the ").map(|rest| format!("The {rest}")).unwrap_or(text)
    }

    /// Which key of the shortcuts' own keyboard a key left of the space bar is: the one in the same place,
    /// or the one with the same meaning.
    pub fn stands_for(self, key: Key, layout: Layout) -> Key {
        let there = Keyboard::of(self.habits).bottom_row();
        match self.keyboard.bottom_row().iter().position(|k| k.key == key) {
            Some(place) if layout == Layout::Copied => there[place].key,
            _ => key,
        }
    }

    pub fn habits_name(self) -> &'static str {
        match self.habits {
            Convention::Mac => "Mac",
            Convention::Win => "Windows",
        }
    }

    /// The shortcuts the user did not choose.
    pub fn other_habits(self) -> &'static str {
        let other = if self.habits == Convention::Mac { Convention::Win } else { Convention::Mac };
        Mix { habits: other, ..self }.habits_name()
    }

    pub fn system_name(self) -> &'static str {
        match self.computer {
            Os::Windows => "Windows",
            Os::Macos => "macOS",
            Os::Linux => "Linux",
        }
    }

    /// The key that belongs to the computer.
    pub fn system_key(self) -> &'static str {
        match self.computer {
            Os::Windows => "Windows key",
            Os::Macos => "Command key",
            Os::Linux => "Super key",
        }
    }

    /// What can be typed into the search: words, what the user presses, and what the computer gets.
    pub fn search_hint(self) -> String {
        let pressed = if self.habits == Convention::Mac { "⌘⇧4" } else { "Ctrl+C" };
        format!("Search: screenshot, {pressed}, {} …", Words::on(self.computer).example)
    }

    pub fn face(self, key: Key, part: Part) -> Face {
        let own = self.keyboard.print(key);
        let theirs = if self.computer == Os::Macos { Keyboard::Mac } else { Keyboard::Windows };
        let system = match self.computer {
            // Only a Windows keyboard has the four panes for it.
            Os::Linux if self.keyboard == Keyboard::Mac => Print::Text("Super"),
            _ => theirs.print(Key::MetaLeft),
        };
        let (look, print) = match part {
            Part::Role(Role::Win) if self.has_their_windows_key() => (Look::Shortcuts, own),
            Part::Role(Role::Win) | Part::Key(Key::MetaLeft | Key::MetaRight) => {
                (if system == own { Look::Own } else { Look::System }, system)
            }
            Part::Role(_) => (Look::Shortcuts, own),
            // Itself, or the same key on the other side.
            Part::Key(k) if self.keyboard.print(k) == own => (Look::Own, own),
            Part::Key(k) => (Look::Shortcuts, theirs.print(k)),
        };
        Face { look, print }
    }

    /// "Left ⌘": what to call a key of this keyboard.
    pub fn name(self, key: Key) -> String {
        match key {
            Key::CapsLock => "Caps Lock key".into(),
            _ => format!("{} {}", if is_left(key) { "Left" } else { "Right" }, self.sign(key)),
        }
    }

    /// The same within a sentence.
    pub fn mention(self, key: Key) -> String {
        format!("{} {}", if is_left(key) { "left" } else { "right" }, self.sign(key))
    }

    pub fn sign(self, key: Key) -> &'static str {
        match self.keyboard.print(key) {
            Print::Text(t) => t,
            Print::Panes => "Win",
        }
    }

    /// What a key with this part does on this computer.
    pub fn does(self, key: Key, part: Part) -> String {
        let alt = |mac: bool| if mac { "Option" } else { "Alt" };
        let control = |mac: bool| if mac { "Control" } else { "Ctrl" };
        let (habits, computer) = (self.habits == Convention::Mac, self.computer == Os::Macos);
        match part {
            Part::Role(Role::Win) if self.has_their_windows_key() => self.layout_key().into(),
            Part::Role(Role::Win) | Part::Key(Key::MetaLeft | Key::MetaRight) => self.system_key().into(),
            // Nothing on a Windows keyboard says which key is ⌘.
            Part::Role(Role::Cmd) if self.keyboard == Keyboard::Windows => "Command".into(),
            Part::Role(Role::Cmd) if key == Key::ControlRight => {
                format!("Same as {}", self.sign(Key::MetaLeft))
            }
            Part::Role(Role::Cmd) => "Shortcuts".into(),
            Part::Role(Role::Opt) if habits != computer => format!("{} ({})", alt(habits), alt(computer)),
            Part::Role(Role::Opt) => alt(habits).into(),
            Part::Role(Role::Ctrl) => control(habits).into(),
            Part::Key(Key::AltLeft | Key::AltRight) => alt(computer).into(),
            Part::Key(Key::ControlLeft | Key::ControlRight) => control(computer).into(),
            Part::Key(Key::CapsLock) => "Caps Lock".into(),
            _ => String::new(),
        }
    }
}
