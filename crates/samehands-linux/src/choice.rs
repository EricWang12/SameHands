//! Which keyboards the window offers the user to choose from.

use crate::keyboards::Plugged;
use samehands_host::keyboards::FoundKeyboard;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// The keyboards that the user knows of, as the settings call them: a letter was typed on them once, or the
/// settings left them out. A mouse can have a keyboard in it too, and nobody should have to wonder what
/// that one is.
pub struct Known {
    ids: BTreeSet<String>,
    file: PathBuf,
}

impl Known {
    /// `file`: where they are kept for the next start, one in each line.
    pub fn new(file: PathBuf) -> Known {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        Known { ids: text.lines().map(str::to_string).collect(), file }
    }

    /// Those of `plugged` that the user knows of, sorted by name.
    pub fn choice(&mut self, plugged: &[Plugged], left_out: &BTreeSet<String>) -> Vec<FoundKeyboard> {
        let before = self.ids.len();
        let known = plugged.iter().filter(|k| k.typed || left_out.contains(&k.id));
        self.ids.extend(known.map(|k| k.id.clone()));
        if self.ids.len() != before {
            self.keep();
        }
        let mut models = BTreeMap::<&str, (&str, BTreeSet<&str>)>::new();
        for k in plugged.iter().filter(|k| self.ids.contains(&k.id)) {
            let (name, places) = models.entry(&k.id).or_insert((&k.name, BTreeSet::new()));
            // If one keyboard is two devices, the longer name says what the other one is for.
            *name = std::cmp::min_by_key(*name, &k.name, |n| n.len());
            places.insert(&k.place);
        }
        let mut all: Vec<_> = models
            .into_iter()
            .map(|(id, (name, places))| FoundKeyboard {
                id: id.into(),
                name: name.into(),
                count: places.len(),
            })
            .collect();
        all.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
        all
    }

    /// If this fails, the user has to type on them again after the next start.
    fn keep(&self) {
        let text: String = self.ids.iter().map(|id| format!("{id}\n")).collect();
        let folder = self.file.parent().map_or(Ok(()), std::fs::create_dir_all);
        if let Err(e) = folder.and_then(|()| std::fs::write(&self.file, text)) {
            crate::log_warn!("{}: {e}", self.file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugged(id: &str, name: &str, typed: bool) -> Plugged {
        Plugged { id: id.into(), name: name.into(), place: String::new(), typed }
    }

    /// A folder that goes away with the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("samehands-choice-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            Folder(dir)
        }

        fn known(&self) -> Known {
            Known::new(self.0.join("in").join("keyboards"))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn names(choice: Vec<FoundKeyboard>) -> Vec<String> {
        choice.into_iter().map(|k| format!("{} {} = {}", k.count, k.name, k.id)).collect()
    }

    #[test]
    fn only_what_a_person_types_on_is_a_keyboard() {
        let folder = Folder::new("typed");
        let (mut known, none) = (folder.known(), BTreeSet::new());
        let desk = |typed| plugged("05ac:024f", "Apple Keyboard", typed);
        let mouse = plugged("1532:0084", "Gaming Mouse", false);
        assert_eq!(names(known.choice(&[desk(false), mouse.clone()], &none)), [""; 0]);
        assert_eq!(
            names(known.choice(&[desk(true), mouse.clone()], &none)),
            ["1 Apple Keyboard = 05ac:024f"]
        );
        // It was unplugged and is new now, or the computer started again.
        assert_eq!(names(known.choice(std::slice::from_ref(&mouse), &none)), [""; 0]);
        let after = names(folder.known().choice(&[desk(false), mouse], &none));
        assert_eq!(after, ["1 Apple Keyboard = 05ac:024f"]);
    }

    /// Whoever leaves a keyboard out must be able to take it back, and to see it afterwards.
    #[test]
    fn what_is_left_out_can_be_chosen_again() {
        let folder = Folder::new("left-out");
        let (mut known, all) = (folder.known(), [plugged("0001:0001", "Built-in keyboard", false)]);
        let left_out = BTreeSet::from(["0001:0001".to_string(), "dead:beef".to_string()]);
        for out in [left_out, BTreeSet::new()] {
            assert_eq!(names(known.choice(&all, &out)), ["1 Built-in keyboard = 0001:0001"]);
        }
    }

    #[test]
    fn one_keyboard_with_two_devices_is_one_choice() {
        let folder = Folder::new("two");
        let all = [
            plugged("1532:000b", "Razer BlackWidow Keyboard", true),
            plugged("0001:0001", "PS/2 keyboard", true),
            plugged("1532:000b", "Razer BlackWidow", false),
        ];
        let choice = names(folder.known().choice(&all, &BTreeSet::new()));
        assert_eq!(choice, ["1 PS/2 keyboard = 0001:0001", "1 Razer BlackWidow = 1532:000b"]);
    }

    /// They are on or off together, and the window says so.
    #[test]
    fn two_keyboards_of_one_model_are_counted() {
        let folder = Folder::new("same");
        let at =
            |place: &str, name, typed| Plugged { place: place.into(), ..plugged("1532:000b", name, typed) };
        let all = [
            at("port 1", "Razer BlackWidow Keyboard", true),
            at("port 1", "Razer BlackWidow", false),
            at("port 2", "Razer BlackWidow Keyboard", false),
            at("port 2", "Razer BlackWidow", false),
        ];
        assert_eq!(names(folder.known().choice(&all, &BTreeSet::new())), ["2 Razer BlackWidow = 1532:000b"]);
    }
}
