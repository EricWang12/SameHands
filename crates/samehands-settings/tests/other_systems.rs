//! Clicks through the window as it is on Linux and on a Mac, with a pretend computer. Runs everywhere.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use samehands_config::builtin;
use samehands_config::shortcuts::{Row, RowOrigin, RowState, library};
use samehands_config::terminals::Front;
use samehands_core::config::KeyboardProfile;
use samehands_core::{Key, Os};
use samehands_host::configio::ConfigRoot;
use samehands_host::keyboards::FoundKeyboard;
use samehands_host::record::{Recorded, Recorder};
use samehands_host::switch::{Power, Wanted};
use samehands_settings::app::{App, Page};
use samehands_settings::host::{Computer, Host, Job, Snapshot};
use samehands_settings::model::Model;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

/// Notes what it was asked to do and does nothing.
struct Fake {
    now: Snapshot,
    calls: Vec<&'static str>,
    apps: Vec<Front>,
    front: Option<Front>,
    /// The keys that the user presses as soon as they are asked to.
    keys: Vec<Key>,
    recorded: VecDeque<Recorded>,
}

impl Host for Fake {
    fn snapshot(&self) -> Option<Snapshot> {
        Some(self.now.clone())
    }
    fn set_wanted(&mut self, _: &Wanted) {}
    fn turn_on(&mut self) {
        self.calls.push("turn on");
    }
    fn turn_off(&mut self) {
        self.calls.push("turn off");
    }
    fn job(&self) -> Job {
        Job::Idle
    }
    fn clear_job(&mut self) {}
    fn open_rival(&mut self) -> Result<(), String> {
        Err("keyd has taken the keyboard.".into())
    }
    fn restart(&mut self) -> Result<(), String> {
        self.calls.push("restart");
        Ok(())
    }
    fn open_in_editor(&mut self, _: &Path) {}
    fn open_page(&mut self, _: &str) -> Result<(), String> {
        self.calls.push("page");
        Ok(())
    }
    fn open_apps(&mut self) -> Vec<Front> {
        self.apps.clone()
    }
    fn record(&mut self, keyboard: &KeyboardProfile) -> Result<(), String> {
        let mut recorder = Recorder::new(keyboard.clone());
        self.recorded = self.keys.iter().filter_map(|k| recorder.event(*k, false)).collect();
        Ok(())
    }
    fn recorded(&mut self) -> Option<Recorded> {
        self.recorded.pop_front()
    }
    fn stop_recording(&mut self) {}
    fn watch_front(&mut self, _: Vec<String>) {}
    fn front(&mut self) -> Option<Front> {
        self.front.take()
    }
    fn stop_watching(&mut self) {}
}

fn app(name: &str, exe: &str, class: &str) -> Front {
    Front { name: name.into(), exe: exe.into(), class: class.into(), ..Front::default() }
}

struct Window {
    h: Harness<'static, App<Fake>>,
    dir: PathBuf,
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Window {
    fn open(os: Os, power: Power, page: Page, file: Option<&str>) -> Window {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("samehands-other-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        if let Some(t) = file {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("samehands.toml"), t).unwrap();
        }
        let name = if os == Os::Linux { "Ubuntu 24.04" } else { "macOS 26" }.to_string();
        let (files, chess) =
            (app("Files", "nautilus", "org.gnome.Nautilus"), app("Chess", "", "com.apple.Chess"));
        let now = Snapshot {
            power,
            working: power == Power::On,
            rival: matches!(power, Power::Steps { rival: true, .. }),
            apple_keyboard: Some("USB"),
            keyboards: Vec::new(),
            computer: Computer { name, note: "Detected, supported" },
        };
        let root = ConfigRoot { path: dir.clone(), chosen_by: "test", overlay: None };
        let apps = vec![if os == Os::Linux { files } else { chess }];
        let (keys, recorded) = (Vec::new(), VecDeque::new());
        let fake = Fake { now, calls: Vec::new(), apps, front: None, keys, recorded };
        let mut app = App::new(&eframe::egui::Context::default(), Model::open(root, os), fake);
        app.page = page;
        let h = Harness::builder()
            .with_size([1040.0, 760.0])
            .with_context_setup(samehands_settings::theme::install)
            .build_ui_state(|ui, app: &mut App<Fake>| app.show(ui), app);
        let mut w = Window { h, dir };
        w.settle();
        w
    }

    /// A few frames: enough for clicks and animations to land.
    fn settle(&mut self) {
        self.h.run_steps(12);
    }

    fn becomes(&mut self, power: Power) {
        let now = &mut self.h.state_mut().host.now;
        now.power = power;
        now.working = power == Power::On;
        now.rival = matches!(power, Power::Steps { rival: true, .. });
        self.settle();
    }

    fn sees(&self, text: &str) -> bool {
        self.h.query_all_by_label_contains(text).next().is_some()
    }

    #[track_caller]
    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click_accesskit();
        self.settle();
    }

    fn calls(&self) -> &[&'static str] {
        &self.h.state().host.calls
    }

    /// What the settings file says now.
    fn file(&self) -> String {
        std::fs::read_to_string(self.dir.join("samehands.toml")).unwrap()
    }

    /// Everything the page says, on the screen or to a screen reader.
    fn texts(&self) -> Vec<String> {
        let of = |n: egui_kittest::Node| {
            let n = n.accesskit_node();
            [n.label(), n.value(), n.description()]
        };
        self.h.query_all_by(|_| true).flat_map(of).flatten().collect()
    }
}

const STEPS: Power = Power::Steps { install: false, rival: false, restart: true };

/// No administrator, no steps to agree to: a click turns it on. A new login may be needed, once.
#[test]
fn on_linux_a_click_turns_it_on() {
    let mut w = Window::open(Os::Linux, Power::Off, Page::Setup, None);
    assert!(w.sees("Your keyboard works the way Linux sets it up"));
    w.click("Same Hands");
    assert_eq!(w.calls(), ["turn on"]);
    w.becomes(STEPS);
    assert!(w.sees("One step left") && w.sees("Then Mac shortcuts work"));
    w.click("Log out…");
    assert!(w.sees("Log out now?") && w.sees("Save your work first"));
    w.click("Not now");
    w.click("Log out…");
    w.click("Log out");
    assert_eq!(w.calls(), ["turn on", "restart"]);
    w.becomes(Power::On);
    assert!(w.sees("Mac shortcuts work in your apps"));
    w.click("Same Hands");
    assert!(w.sees("Mac shortcuts stop at once"));
    w.click("Turn off…");
    assert_eq!(w.calls().last(), Some(&"turn off"));
}

/// A Mac wants one permission, which only the user can give. Nothing has to start again.
#[test]
fn on_a_mac_one_permission_is_missing() {
    let mut w = Window::open(Os::Macos, Power::Off, Page::Setup, None);
    assert!(w.sees("Your keyboard works the way macOS sets it up"));
    // Nobody looks for the keyboard that is built in.
    assert!(w.texts().contains(&"Built in, or any Apple keyboard".to_string()));
    w.click("Same Hands");
    assert_eq!(w.calls(), ["turn on"]);
    w.becomes(Power::Steps { install: true, rival: false, restart: false });
    assert!(w.sees("One step left") && w.sees("Then Windows shortcuts work"));
    assert!(w.sees("Allow it in System Settings"));
    w.click("Open Settings…");
    assert_eq!(w.calls(), ["turn on", "turn on"]);
    w.becomes(Power::On);
    assert!(w.sees("Windows shortcuts work in your apps"));
    // There is no icon beside the clock to click on.
    w.becomes(Power::Paused);
    assert!(w.sees("To go on, press both Shift keys and Esc, twice."));
}

/// Only Windows has PowerToys. What else has the keyboard is something only the computer can say.
#[test]
fn another_program_with_the_keyboard_is_named() {
    for os in [Os::Linux, Os::Macos] {
        let power = Power::Steps { install: false, rival: true, restart: false };
        let shortcuts = if os == Os::Linux { "mac" } else { "windows" };
        let file = format!("version = 1\n[profile]\nshortcuts = \"{shortcuts}\"\n");
        let mut w = Window::open(os, power, Page::Setup, Some(&file));
        assert!(w.sees("Stop the other program"), "{os:?}");
        w.click("Which one?");
        assert!(w.sees("keyd has taken the keyboard."));
    }
}

/// The words of one system have no place in the window of another. Its own name is there only where the
/// user chooses a keyboard or shortcuts.
#[test]
fn nobody_reads_about_another_system() {
    let choices = [
        "Windows keyboard",
        "Windows shortcuts",
        "Any keyboard with a Windows key",
        "Windows",
        "Mac",
        "Linux",
    ];
    let only_there = ["PowerToys", "PC", "Start menu", "WSL", "taskbar"];
    let foreign = [
        (Os::Linux, vec!["Windows", "Win+", "macOS", "Finder", "Dock"]),
        // There the shortcuts are those of Windows, so its name is in the headline.
        (Os::Macos, vec!["GNOME", "Ubuntu", "Linux", "Super", "top bar"]),
    ];
    let powers = [
        Power::Off,
        STEPS,
        Power::Steps { install: false, rival: true, restart: true },
        Power::On,
        Power::Paused,
        Power::NotRunning,
    ];
    let pages = [Page::Setup, Page::Shortcuts, Page::Terminals, Page::Feedback];
    for (os, mut foreign) in foreign {
        foreign.extend(only_there);
        for (power, page) in powers.into_iter().flat_map(|p| pages.map(|page| (p, page))) {
            let w = Window::open(os, power, page, None);
            let texts = w.texts();
            assert!(texts.len() > 6, "{page:?} says something: {texts:?}");
            for text in texts.iter().filter(|t| !choices.contains(&t.as_str())) {
                let word = foreign.iter().find(|word| text.contains(**word));
                assert_eq!(word, None, "{os:?}, {page:?}, {power:?}: {text}");
            }
        }
    }
}

/// What nobody can set where the shortcuts are the computer's own.
#[test]
fn shortcuts_the_computer_does_by_itself_have_no_list() {
    for (os, habits, own) in [(Os::Linux, "windows", "Windows"), (Os::Macos, "mac", "Mac")] {
        let file = format!("version = 1\n[profile]\nshortcuts = \"{habits}\"\n");
        for page in [Page::Shortcuts, Page::Terminals] {
            let w = Window::open(os, Power::NotNeeded, page, Some(&file));
            assert!(w.sees("nothing to set here"), "{os:?}, {page:?}: {:?}", w.texts());
            assert!(w.sees(&format!("{own} shortcuts")), "{os:?}, {page:?}");
        }
    }
}

/// The rows of the user's own in a file, as the list shows them.
fn own_rows(file: &str, os: Os) -> Vec<Row> {
    library(file, os).rows.into_iter().filter(|r| r.origin != RowOrigin::Default).collect()
}

/// With Windows shortcuts on a Mac, what the user presses is a Windows shortcut, and what the Mac gets is
/// one of its own.
#[test]
fn a_mac_records_windows_shortcuts() {
    let mut w = Window::open(Os::Macos, Power::On, Page::Shortcuts, None);
    w.h.state_mut().host.keys = vec![Key::ControlLeft, Key::ShiftLeft, Key::KeyK];
    w.click("Add a shortcut");
    w.click("Screenshot of the whole screen");
    w.click("Save");
    assert!(w.sees("Saved Ctrl+Shift+K."), "{:?}", w.texts());
    let file = w.file();
    assert!(file.contains("\"ctrl+shift+k\""), "{file}");
    let rows = own_rows(&file, Os::Macos);
    let says: Vec<_> = rows.iter().map(|r| (r.title.as_str(), r.result.as_str(), r.state)).collect();
    assert_eq!(says, [("Screenshot of the whole screen", "⇧⌘3", RowState::On)], "{file}");
    assert!(w.sees("Screenshot of the whole screen, Ctrl+Shift+K, ⇧⌘3, Everywhere"), "{:?}", w.texts());
}

/// A shortcut can be anything the Mac has a shortcut for, and for one app only.
#[test]
fn a_mac_records_what_a_shortcut_presses() {
    let mut w = Window::open(Os::Macos, Power::On, Page::Shortcuts, None);
    w.h.state_mut().host.keys = vec![Key::AltLeft, Key::KeyK];
    w.click("Add a shortcut");
    w.h.state_mut().host.keys = vec![Key::ControlLeft, Key::KeyT];
    w.click("Press a Mac shortcut instead");
    assert!(w.sees("⌘T"), "{:?}", w.texts());
    w.click("Where it works: Everywhere");
    w.click("Chess");
    w.click("Save");
    let file = w.file();
    assert!(file.contains("bundle_id = [\"com.apple.Chess\"]"), "{file}");
    let rows = own_rows(&file, Os::Macos);
    let says: Vec<_> = rows.iter().map(|r| (r.place.as_str(), r.result.as_str(), r.state)).collect();
    assert_eq!(says, [("Chess", "⌘T", RowState::On)], "{file}");
}

/// Keys that do something already are not taken without a word.
#[test]
fn a_mac_tells_what_the_keys_do_already() {
    let mut w = Window::open(Os::Macos, Power::On, Page::Shortcuts, None);
    w.h.state_mut().host.keys = vec![Key::ControlLeft, Key::KeyC];
    w.click("Add a shortcut");
    w.click("Screenshot of the whole screen");
    assert!(w.sees("Ctrl+C is “Copy” now. Your shortcut replaces it."), "{:?}", w.texts());
}

/// While the user presses a shortcut, the window says which key is which there.
#[test]
fn a_mac_says_how_to_press_its_shortcuts() {
    let mut w = Window::open(Os::Macos, Power::On, Page::Shortcuts, None);
    w.h.state_mut().host.keys = vec![Key::ControlLeft, Key::ShiftLeft];
    w.click("Add a shortcut");
    let held = |w: &Window| w.texts().contains(&"CtrlShift".to_string());
    assert!(held(&w), "{:?}", w.texts());
    w.click("Press a Mac shortcut instead");
    assert!(w.sees("Press the Mac shortcut. Ctrl is ⌘, Alt is ⌥, your Windows key is ⌃."), "{:?}", w.texts());
    assert!(held(&w), "{:?}", w.texts());
}

/// The Setup page on a Mac: with Windows shortcuts the Windows key is one of the user's own, and with Mac
/// shortcuts nothing is translated, so there is nothing to choose but the places of the keys.
#[test]
fn what_the_keys_do_on_a_mac() {
    let page = |keyboard: &str, shortcuts: &str| {
        let file =
            format!("version = 1\n[profile]\nkeyboard = \"{keyboard}\"\nshortcuts = \"{shortcuts}\"\n");
        Window::open(Os::Macos, Power::On, Page::Setup, Some(&file)).texts()
    };
    let keys = |texts: &[String]| {
        let sides = |t: &&String| t.starts_with("Left ") || t.starts_with("Right ");
        texts.iter().filter(sides).cloned().collect::<Vec<_>>()
    };
    let has = |texts: &[String], what: &str| texts.iter().filter(|t| t.contains(what)).count();

    let texts = page("apple", "windows");
    assert_eq!(
        keys(&texts),
        [
            "Left ⌃: Ctrl",
            "Left ⌥: Windows key",
            "Left ⌘: Alt (Option)",
            "Right ⌘: Alt (Option)",
            "Right ⌥: Windows key",
            "Right ⌃: Ctrl"
        ]
    );
    assert_eq!((has(&texts, "The Windows key"), has(&texts, "Command key")), (1, 0), "{texts:?}");

    let texts = page("pc", "mac");
    assert_eq!(
        keys(&texts),
        [
            "Left Ctrl: Control",
            "Left Win: Option",
            "Left Alt: Command key",
            "Right Alt: Option",
            "Right Win: Command key",
            "Right Ctrl: Control"
        ]
    );
    assert_eq!((has(&texts, "The Command key"), has(&texts, "click another key")), (1, 0), "{texts:?}");

    // Every key is what it says.
    for (keyboard, shortcuts, headline) in [("pc", "windows", 1), ("apple", "mac", 0)] {
        let texts = page(keyboard, shortcuts);
        assert_eq!(keys(&texts), [""; 0]);
        let more = ["key for it", "The Command key", "The Windows key", "shortcuts work", "What the keys do"];
        let more: usize = more.iter().map(|m| has(&texts, m)).sum();
        // "Windows shortcuts work in your apps." is the headline of one of them.
        assert_eq!(more, headline, "{keyboard}, {shortcuts}: {texts:?}");
    }
}

/// Every example in the search field finds something.
#[test]
fn the_examples_for_the_search_find_something() {
    for os in Os::ALL {
        let lib = library(builtin::starter(os), os);
        let hint = samehands_settings::mix::Mix::of(&lib).search_hint();
        let examples = hint.trim_start_matches("Search: ").trim_end_matches(" …").split(", ");
        for example in examples {
            assert!(lib.rows.iter().any(|r| r.matches(example)), "{os:?}: {example} in “{hint}”");
        }
    }
}

/// With Windows shortcuts on a Mac, Ctrl is ⌘ everywhere but there.
#[test]
fn a_mac_says_which_terminals_it_knows() {
    let w = Window::open(Os::Macos, Power::On, Page::Terminals, None);
    assert!(w.sees("Ctrl+C stops a program, and Ctrl+Shift+C copies"), "{:?}", w.texts());
    assert!(w.sees("Ghostty") && w.sees("iTerm2") && w.sees("Terminal"));
}

#[test]
fn terminals_on_linux_are_whole_windows() {
    let mut w = Window::open(Os::Linux, Power::On, Page::Terminals, None);
    assert!(w.sees("GNOME Terminal, ⌘C presses Ctrl+Insert") && w.sees("kitty, ⌘C presses Ctrl+Shift+C"));
    // There is no list for them, only a word about them.
    assert!(w.sees("VS Code and Cursor"));
    assert!(w.h.query_by_label("Terminals inside other apps").is_none());
    w.click("Add a terminal");
    w.h.state_mut().host.front = Some(app("Rio", "rio", "rio"));
    w.settle();
    w.h.run_steps(12);
    assert!(w.sees("Same Hands cannot find the terminal in “Rio”"), "{:?}", w.texts());
    w.click("Add the whole window");
    assert!(w.sees("Rio, ⌘C presses Ctrl+Insert"));
    let file = w.file();
    assert!(file.contains("linux") && file.contains("class") && file.contains("\"rio\""), "{file}");
}

const HEADING: &str = "Use Same Hands on";

fn found(id: &str, name: &str, count: usize) -> FoundKeyboard {
    FoundKeyboard { id: id.into(), name: name.into(), count }
}

/// The Setup page on Linux with these keyboards connected.
fn with_keyboards(found: &[FoundKeyboard], file: Option<&str>) -> Window {
    let file = file.unwrap_or(builtin::starter(Os::Linux));
    let mut w = Window::open(Os::Linux, Power::On, Page::Setup, Some(file));
    w.h.state_mut().host.now.keyboards = found.to_vec();
    w.settle();
    w
}

fn left_out(w: &Window) -> Vec<String> {
    library(&w.file(), Os::Linux).left_out
}

/// Someone with a laptop and a keyboard on the desk can keep one of them as it is.
#[test]
fn with_several_keyboards_each_can_be_left_out() {
    let (laptop, desk) = (found("1234:0001", "Built-in keyboard", 1), found("1234:0002", "Desk keyboard", 1));
    let mut w = with_keyboards(&[laptop.clone(), desk.clone()], None);
    assert!(w.sees(HEADING), "{:?}", w.texts());
    assert_eq!(left_out(&w), [""; 0]);
    w.click("Built-in keyboard");
    assert_eq!(left_out(&w), [laptop.id]);
    assert!(w.file().contains("name = \"Built-in keyboard\""), "{}", w.file());
    // To use it on none there is the switch at the top.
    assert!(w.h.get_by_label("Desk keyboard").accesskit_node().is_disabled());
    w.click("Built-in keyboard");
    assert_eq!(left_out(&w), [""; 0]);
}

/// Without a mouse: the message about a change comes and goes, and the focus stays where it is.
#[test]
fn the_focus_stays_after_a_change() {
    let laptop = "Built-in keyboard";
    let mut w =
        with_keyboards(&[found("1234:0001", laptop, 1), found("1234:0002", "Desk keyboard", 1)], None);
    w.h.get_by_label(laptop).focus();
    w.settle();
    for off in [true, false, true] {
        w.h.key_press(eframe::egui::Key::Space);
        w.settle();
        assert_eq!(!left_out(&w).is_empty(), off);
        assert!(w.h.get_by_label(laptop).accesskit_node().is_focused(), "{off}");
    }
    let message = "Dismiss";
    assert!(w.sees(message), "{:?}", w.texts());
    w.h.run_steps(60);
    assert!(!w.sees(message) && w.h.get_by_label(laptop).accesskit_node().is_focused());
}

/// What was just chosen is still there for the keyboard and a screen reader. Choosing it again does nothing.
#[test]
fn a_chosen_card_keeps_the_focus() {
    let mut w = Window::open(Os::Linux, Power::On, Page::Setup, Some(builtin::starter(Os::Linux)));
    for card in ["Windows keyboard", "Windows shortcuts", "Mac shortcuts"] {
        w.h.get_by_label(card).focus();
        w.settle();
        w.h.key_press(eframe::egui::Key::Space);
        w.settle();
        let node = w.h.get_by_label(card);
        assert!(node.accesskit_node().is_focused(), "{card}");
        assert_eq!(node.accesskit_node().toggled(), Some(true.into()), "{card}");
        w.click("Dismiss");
        let file = w.file();
        w.click(card);
        assert!(w.file() == file && !w.sees("Dismiss"), "{card}: {:?}", w.texts());
    }
}

/// Someone changes something and then types: what they type arrives, also when the message goes meanwhile.
#[test]
fn typing_goes_on_when_a_message_goes() {
    for field in ["Search shortcuts", "Search what it does"] {
        let mut w = with_keyboards(
            &[found("1234:0001", "Built-in keyboard", 1), found("1234:0002", "Desk keyboard", 1)],
            None,
        );
        w.h.state_mut().host.keys = vec![Key::MetaLeft, Key::KeyJ];
        let editor = (field == "Search what it does").then_some("Add a shortcut");
        for button in ["Built-in keyboard", "Shortcuts"].into_iter().chain(editor) {
            w.h.get_by_label(button).click_accesskit();
            w.h.run_steps(2);
        }
        w.h.get_by_label(field).focus();
        w.h.run_steps(2);
        w.h.event(eframe::egui::Event::Text("co".into()));
        w.h.run_steps(2);
        assert!(w.sees("Dismiss"), "{:?}", w.texts());
        w.h.run_steps(60);
        assert!(!w.sees("Dismiss"), "{:?}", w.texts());
        w.h.event(eframe::egui::Event::Text("py".into()));
        w.settle();
        assert_eq!(w.h.get_by_label(field).accesskit_node().value().as_deref(), Some("copy"), "{field}");
    }
}

/// A click counts also in the moment in which the message about the last one goes.
#[test]
fn no_click_is_lost_when_a_message_goes() {
    let laptop = "Built-in keyboard";
    let mut w =
        with_keyboards(&[found("1234:0001", laptop, 1), found("1234:0002", "Desk keyboard", 1)], None);
    for steps in [1, 2, 31, 32, 33, 34] {
        let before = left_out(&w);
        w.h.get_by_label(laptop).click_accesskit();
        w.h.run_steps(steps);
        assert_ne!(left_out(&w), before, "after {steps} steps");
    }
}

/// No question without two answers.
#[test]
fn with_one_keyboard_there_is_nothing_to_choose() {
    let laptop = found("1234:0001", "Built-in keyboard", 1);
    for few in [vec![], vec![laptop.clone()], vec![found("1234:0001", "Desk keyboard", 2)]] {
        assert!(!with_keyboards(&few, None).sees(HEADING), "{few:?}");
    }
    // But whoever has only the one that was left out must be able to use it again.
    let file = "version = 1\n[device.\"1234:0001\"]\nenabled = false\n";
    let mut w = with_keyboards(&[laptop], Some(file));
    assert!(w.sees(HEADING), "{:?}", w.texts());
    w.click("Built-in keyboard");
    assert!(left_out(&w).is_empty() && !w.sees(HEADING), "{}", w.file());
}

/// Two of one model cannot be told apart, and the window says so.
#[test]
fn keyboards_of_one_model_go_together() {
    let (laptop, desk) = (found("1234:0001", "Built-in keyboard", 1), found("1234:0002", "Desk keyboard", 2));
    let note = "Two of the same model are on or off together.";
    let w = with_keyboards(&[laptop.clone(), desk], None);
    assert!(w.sees("Desk keyboard (2)") && w.sees(note), "{:?}", w.texts());
    assert!(!with_keyboards(&[laptop, found("1234:0002", "Desk keyboard", 1)], None).sees(note));
}

/// A choice without an effect is not shown: where the system cannot tell keyboards apart, and where
/// Same Hands has nothing to do.
#[test]
fn no_choice_of_keyboards_without_an_effect() {
    for os in [Os::Linux, Os::Macos] {
        assert!(!Window::open(os, Power::On, Page::Setup, None).sees(HEADING), "{os:?}");
    }
    let mut w = with_keyboards(
        &[found("1234:0001", "Built-in keyboard", 1), found("1234:0002", "Desk keyboard", 1)],
        None,
    );
    w.becomes(Power::NotNeeded);
    assert!(!w.sees(HEADING), "{:?}", w.texts());
}

#[test]
fn feedback_says_which_system_it_is_about() {
    for (os, about) in [
        (Os::Linux, "(on) · Ubuntu 24.04 · Mac keyboard · Mac shortcuts"),
        (Os::Macos, "(on) · macOS 26 · Mac keyboard · Windows shortcuts"),
    ] {
        let mut w = Window::open(os, Power::On, Page::Feedback, None);
        assert!(w.sees(about), "{os:?}: {:?}", w.texts());
        w.click("Give it a star");
        assert_eq!(w.calls(), ["page"], "{os:?}");
    }
}
