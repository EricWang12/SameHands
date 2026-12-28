//! Recording a shortcut: the window gets its own keys, and no permission is needed for that. Shortcuts that
//! the Mac takes for itself, like ⌘Space, never come here.

use crate::event::{Held, Raw};
use samehands_core::Key;
use samehands_core::config::{BelowHookFacts, KeyboardProfile};
use samehands_core::normalize::Places;
use samehands_host::record::{IDLE, LINGER, Recorded, Recorder};
use std::collections::VecDeque;
use std::time::Instant;

/// One recording. Dropping it gives the keyboard back.
#[cfg(target_os = "macos")]
pub struct Recording {
    keys: std::rc::Rc<std::cell::RefCell<Keys>>,
    _monitor: crate::sys::Monitor,
    _mark: crate::status::Mark,
}

#[cfg(target_os = "macos")]
impl Recording {
    /// `keyboard`, `below`: the keys in the user's settings. `wake` runs after every key.
    pub fn start(
        keyboard: KeyboardProfile,
        below: BelowHookFacts,
        wake: impl Fn() + 'static,
    ) -> Result<Recording, String> {
        // The engine has to let the keys pass, or the window gets what it made of them.
        let mark = crate::status::Mark::new(&crate::paths::state_dir()).map_err(|e| e.to_string())?;
        let keys = std::rc::Rc::new(std::cell::RefCell::new(Keys::new(keyboard, below, Instant::now())));
        let theirs = keys.clone();
        let take = move |raw: &Raw| {
            let taken = theirs.borrow_mut().key(raw, Instant::now());
            wake();
            taken
        };
        let monitor = crate::sys::Monitor::new(take).ok_or("macOS does not let this window see its keys.")?;
        Ok(Recording { keys, _monitor: monitor, _mark: mark })
    }

    /// The next event, if there is one.
    pub fn poll(&self) -> Option<Recorded> {
        self.keys.borrow_mut().poll(Instant::now())
    }
}

/// Turns the keys of the window into a chord. Pure.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct Keys {
    recorder: Recorder,
    places: Places,
    held: Held,
    /// Where the user's settings put the keys.
    below: BelowHookFacts,
    /// What the window does not know yet.
    news: VecDeque<Recorded>,
    /// The last key, or the beginning.
    last: Instant,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl Keys {
    fn new(keyboard: KeyboardProfile, below: BelowHookFacts, now: Instant) -> Keys {
        let (recorder, news) = (Recorder::new(keyboard), VecDeque::new());
        Keys { recorder, places: Places::default(), held: Held::default(), below, news, last: now }
    }

    /// Whether the key ends here.
    fn key(&mut self, raw: &Raw, now: Instant) -> bool {
        let late = self.recorder.is_done() && now - self.last > LINGER;
        if late || self.recorder.finished() {
            return false;
        }
        self.last = now;
        let Some(key) = Key::from_kvk(raw.code) else { return true };
        let up = self.held.came_up(key, raw);
        self.held.note(key, up);
        let Some(input) = self.places.input(key, up, 0, &self.below) else { return true };
        if input.up && !self.recorder.holds(input.key) {
            return false; // pressed before the recording began
        }
        self.news.extend(self.recorder.event(input.key, input.up));
        true
    }

    fn poll(&mut self, now: Instant) -> Option<Recorded> {
        if !self.recorder.is_done() && now - self.last > IDLE {
            let end = self.recorder.give_up();
            self.news.push_back(end);
        }
        self.news.pop_front()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pretend::Keyboard;
    use samehands_config::labels::user_chord;
    use samehands_config::shortcuts::library;
    use samehands_config::{AdvisoryFacts, FileKind, HostFacts, SourceFile, compile, with_builtins};
    use samehands_core::Os;
    use std::time::Duration;

    fn keys(keyboard: &str) -> Keys {
        let text = format!("version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"{keyboard}\"\n");
        let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, text.clone())]);
        let out = compile(&files, &HostFacts::on(Os::Macos), &AdvisoryFacts::default(), 1, false);
        Keys::new(library(&text, Os::Macos).keyboard, out.config.below_hook.clone(), Instant::now())
    }

    /// The last thing to show, and whether the keys ended here.
    fn press(k: &mut Keys, keyboard: &mut Keyboard, keys: &str) -> (Option<Recorded>, Vec<bool>) {
        let now = k.last;
        let taken = keyboard.press(keys).iter().map(|r| k.key(r, now)).collect();
        (std::iter::from_fn(|| k.poll(now)).last(), taken)
    }

    #[test]
    fn a_chord_ends_in_the_recorder() {
        let (mut k, mut keyboard) = (keys("pc"), Keyboard::default());
        assert!(matches!(press(&mut k, &mut keyboard, "+ControlLeft").0, Some(Recorded::Holding(_))));
        let (last, taken) = press(&mut k, &mut keyboard, "+ShiftLeft +KeyK");
        let Some(Recorded::Chord(t)) = last else { panic!("{last:?}") };
        assert_eq!((user_chord(&t).as_str(), taken), ("⌃⇧K", vec![true, true]));
        // The window sees nothing of it until everything is up, and then everything.
        assert_eq!(press(&mut k, &mut keyboard, "-KeyK -ShiftLeft -ControlLeft").1, [true; 3]);
        assert_eq!(press(&mut k, &mut keyboard, "+KeyA -KeyA"), (None, vec![false; 2]));
    }

    /// Keys count by the places that the settings give them.
    #[test]
    fn an_apple_keyboard_in_the_order_of_a_pc() {
        let (mut k, mut keyboard) = (keys("apple"), Keyboard::default());
        let (last, _) = press(&mut k, &mut keyboard, "+MetaLeft +F4");
        let Some(Recorded::Chord(t)) = last else { panic!("{last:?}") };
        assert_eq!(user_chord(&t), "⌥ F4", "the key beside the space bar is Alt");
    }

    #[test]
    fn what_was_down_before_is_not_ours() {
        let (mut k, mut keyboard) = (keys("pc"), Keyboard::default());
        assert_eq!(press(&mut k, &mut keyboard, "-Enter"), (None, vec![false]));
    }

    #[test]
    fn nobody_presses_anything() {
        let mut k = keys("pc");
        let later = |s| k.last + Duration::from_secs(s);
        let (soon, late) = (later(9), later(11));
        assert_eq!(k.poll(soon), None);
        assert_eq!(k.poll(late), Some(Recorded::Cancelled));
        assert_eq!(k.poll(late), None);
    }

    /// The Mac does not tell of every key that comes up while ⌘ is held.
    #[test]
    fn a_key_that_never_comes_up() {
        let (mut k, mut keyboard) = (keys("pc"), Keyboard::default());
        press(&mut k, &mut keyboard, "+ControlLeft +KeyK -ControlLeft");
        let raw = keyboard.press("+KeyA")[0];
        let (soon, late) = (k.last + Duration::from_secs(1), k.last + Duration::from_secs(3));
        assert!(!k.key(&raw, late), "after a while the keyboard is the window's again");
        assert!(k.key(&raw, soon));
    }
}
