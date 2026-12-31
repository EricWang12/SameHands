//! Clicks through the window with a pretend PC. Missing glyphs fail these tests too.
#![cfg(windows)]

use eframe::egui::accesskit::Role as Aria;
use eframe::egui::{OutputCommand, Rect, ViewportCommand, ViewportId, WindowLevel, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use samehands_config::edit::Sides;
use samehands_config::terminals::Front;
use samehands_core::config::KeyboardProfile;
use samehands_core::{Convention, Key, Os, Role, RoleSet, Trigger};
use samehands_host::configio::ConfigRoot;
use samehands_host::record::Recorded;
use samehands_host::switch::{Mode, Wanted};
use samehands_settings::app::{App, Page};
use samehands_settings::feedback::Issue;
use samehands_settings::host::{Host, Job, Snapshot, windows_snapshot};
use samehands_settings::model::Model;
use samehands_win::scancode_map::MapState;
use samehands_win::switch::Facts;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const NEW_PC: Facts = Facts {
    needed: true,
    installed: false,
    running: false,
    engine: None,
    map: MapState::NotInstalled,
    map_written: false,
    powertoys: true,
};
const WORKING: Facts = Facts {
    needed: true,
    installed: true,
    running: true,
    engine: Some(Mode::Active),
    map: MapState::Active,
    map_written: true,
    powertoys: false,
};

/// Closed from the tray; a changed key has waited for a restart since before.
const CLOSED: Facts = Facts { running: false, engine: None, map: MapState::PendingReboot, ..WORKING };
/// Turned off, but not restarted yet.
const TURNED_OFF: Facts = Facts {
    installed: false,
    running: false,
    engine: None,
    map: MapState::RemovalPending,
    map_written: false,
    powertoys: false,
    ..WORKING
};

/// Every kind of thing the top of the window can have to say.
const STATES: [Facts; 10] = [
    NEW_PC,
    WORKING,
    Facts { map_written: false, ..WORKING },
    Facts { map: MapState::PendingReboot, ..WORKING },
    Facts { map: MapState::PendingReboot, engine: Some(Mode::Inactive), ..WORKING },
    Facts { powertoys: true, engine: Some(Mode::Inactive), ..WORKING },
    Facts { engine: Some(Mode::Paused), ..WORKING },
    Facts { engine: None, ..WORKING },
    CLOSED,
    TURNED_OFF,
];

/// Notes what it was asked to do and does nothing.
struct FakePc {
    facts: Facts,
    build: u32,
    job: Job,
    calls: Vec<&'static str>,
    keys: Vec<Recorded>,
    recording: bool,
    wanted: Wanted,
    /// The programs not to ask, while the window in front is watched.
    watching: Option<Vec<String>>,
    front: Option<Front>,
    /// The pages of the web that it was asked for. Without a browser, none opens.
    pages: Vec<String>,
    browser: bool,
}

impl Host for FakePc {
    /// The facts of the test, as far as the settings leave them.
    fn snapshot(&self) -> Option<Snapshot> {
        let f = self.facts;
        let gone = matches!(f.map, MapState::NotInstalled | MapState::RemovalPending);
        let clean = gone && self.wanted.map.is_empty();
        let facts = Facts {
            needed: self.wanted != Wanted::default(),
            map_written: f.map_written || clean,
            powertoys: f.powertoys && self.wanted.translate,
            ..f
        };
        Some(windows_snapshot(&facts, Some("USB"), self.build))
    }
    fn set_wanted(&mut self, wanted: &Wanted) {
        self.wanted = wanted.clone();
    }
    fn turn_on(&mut self) {
        self.calls.push("turn on");
    }
    fn turn_off(&mut self) {
        self.calls.push("turn off");
    }
    fn job(&self) -> Job {
        self.job.clone()
    }
    fn clear_job(&mut self) {
        self.job = Job::Idle;
    }
    fn open_rival(&mut self) -> Result<(), String> {
        self.calls.push("powertoys");
        Ok(())
    }
    fn restart(&mut self) -> Result<(), String> {
        self.calls.push("restart");
        Ok(())
    }
    fn open_in_editor(&mut self, _: &Path) {
        self.calls.push("editor");
    }
    fn open_page(&mut self, page: &str) -> Result<(), String> {
        self.pages.push(page.into());
        if self.browser { Ok(()) } else { Err("There is no browser.".into()) }
    }
    fn open_apps(&mut self) -> Vec<Front> {
        let app = |name: &str, exe: &str| Front { name: name.into(), exe: exe.into(), ..Front::default() };
        vec![
            app("Google Chrome", "chrome.exe"),
            app("微信 Notion", "notion.exe"),
            app("Remote Desktop Connection", "mstsc.exe"),
        ]
    }
    fn record(&mut self, _: &KeyboardProfile) -> Result<(), String> {
        self.recording = true;
        Ok(())
    }
    fn recorded(&mut self) -> Option<Recorded> {
        if self.recording && !self.keys.is_empty() { Some(self.keys.remove(0)) } else { None }
    }
    fn stop_recording(&mut self) {
        self.recording = false;
    }
    fn watch_front(&mut self, clear: Vec<String>) {
        self.watching = Some(clear);
    }
    fn front(&mut self) -> Option<Front> {
        self.watching.as_ref().and(self.front.take())
    }
    fn stop_watching(&mut self) {
        self.watching = None;
    }
}

struct Window {
    h: Harness<'static, App<FakePc>>,
    dir: PathBuf,
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Window {
    fn open(facts: Facts, page: Page, file: Option<&str>) -> Window {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("samehands-window-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        if let Some(t) = file {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("samehands.toml"), t).unwrap();
        }
        let root = ConfigRoot { path: dir.clone(), chosen_by: "test", overlay: None };
        let pc = FakePc {
            facts,
            build: 26100,
            job: Job::Idle,
            calls: Vec::new(),
            keys: Vec::new(),
            recording: false,
            wanted: Wanted::default(),
            watching: None,
            front: None,
            pages: Vec::new(),
            browser: true,
        };
        let ctx = eframe::egui::Context::default();
        let mut app = App::new(&ctx, Model::open(root, Os::Windows), pc);
        app.page = page;
        let h = Harness::builder()
            .with_size([1040.0, 760.0])
            .with_context_setup(samehands_settings::theme::install)
            .build_ui_state(|ui, app: &mut App<FakePc>| app.show(ui), app);
        let mut w = Window { h, dir };
        w.settle();
        w
    }

    /// A few frames: enough for clicks and animations to land.
    fn settle(&mut self) {
        self.h.run_steps(12);
    }

    fn sees(&self, text: &str) -> bool {
        self.h.query_all_by_label_contains(text).next().is_some()
    }

    /// The small print of a choice.
    #[track_caller]
    fn says(&self, choice: &str) -> String {
        self.h.get_by_label(choice).accesskit_node().description().unwrap_or_default()
    }

    /// The buttons that do a step.
    fn step_buttons(&self) -> Vec<&'static str> {
        let all = ["Install…", "Allow…", "Turn off…", "Open PowerToys", "Restart…"];
        all.into_iter().filter(|b| self.h.query_all_by_label(b).next().is_some()).collect()
    }

    /// Mac shortcuts work, and the top of the window says so.
    fn is_on(&self) -> bool {
        self.h.query_by_label("On").is_some() && self.sees("Mac shortcuts work in your apps")
    }

    /// The texts and controls above `y`, and where they are.
    fn above(&self, y: f32) -> Vec<(String, Rect)> {
        let shown = [Aria::Label, Aria::Button, Aria::Switch];
        let all = self.h.query_all_by(|n| shown.contains(&n.role()));
        // The words of a label are its value.
        let name = |n: &egui_kittest::Node| n.accesskit_node().label().or(n.accesskit_node().value());
        all.map(|n| (name(&n).unwrap_or_default(), n.rect())).filter(|(_, r)| r.bottom() < y).collect()
    }

    fn resize(&mut self, width: f32) {
        self.h.set_size(vec2(width, 760.0));
        self.settle();
    }

    #[track_caller]
    fn rect(&self, label: &str) -> Rect {
        self.h.get_by_label(label).rect()
    }

    #[track_caller]
    fn click(&mut self, label: &str) {
        self.h.get_by_label(label).click_accesskit();
        self.settle();
    }

    /// A click on the row whose spoken text starts with `title, keys`.
    #[track_caller]
    fn click_row(&mut self, start: &str) {
        self.h.query_all_by_label_contains(start).next().expect(start).click_accesskit();
        self.settle();
    }

    fn press(&mut self, chord: &str) {
        let t = Trigger::parse(chord, Convention::Mac).unwrap().0;
        let first = Recorded::Holding(RoleSet::EMPTY.with(Role::Cmd));
        self.pc().keys.extend([first, Recorded::Chord(t)]);
        self.settle();
    }

    /// The user clicks into another program's window.
    fn click_into(&mut self, name: &str, control: &str, page: bool) {
        let class = if page { "Chrome_WidgetWin_1" } else { "SunAwtFrame" }.to_string();
        let exe = format!("{}.exe", name.to_lowercase());
        let name = name.to_string();
        self.pc().front = Some(Front { name, exe, class, control: control.into(), page, browser: false });
    }

    /// What the window asks of Windows about itself in the next three seconds.
    fn orders(&mut self) -> Vec<ViewportCommand> {
        let mut all = Vec::new();
        for _ in 0..12 {
            self.h.step();
            all.extend(self.h.output().viewport_output[&ViewportId::ROOT].commands.clone());
        }
        all
    }

    /// Writes into the box on the Feedback page.
    fn write(&mut self, text: &str) {
        self.h.get_by_role(Aria::MultilineTextInput).focus();
        self.settle();
        self.h.get_by_role(Aria::MultilineTextInput).type_text(text);
        self.settle();
    }

    fn written(&self) -> Option<String> {
        self.h.get_by_role(Aria::MultilineTextInput).value()
    }

    /// What goes to the clipboard with a click, before a page opens: Ubuntu takes nothing from a window that
    /// is behind the browser.
    fn copied_by(&mut self, label: &str) -> Vec<String> {
        self.h.get_by_label(label).click_accesskit();
        let mut all = Vec::new();
        for _ in 0..12 {
            self.h.step();
            for c in &self.h.output().platform_output.commands {
                if let OutputCommand::CopyText(text) = c {
                    assert_eq!(self.h.state().host.pages, [""; 0], "first the clipboard, then the browser");
                    all.push(text.clone());
                }
            }
        }
        all
    }

    fn pc(&mut self) -> &mut FakePc {
        &mut self.h.state_mut().host
    }

    fn file(&self) -> Option<String> {
        std::fs::read_to_string(self.dir.join("samehands.toml")).ok()
    }

    /// What the row for `keys` in all places says now.
    fn row(&self, title: &str) -> Vec<String> {
        let lib = self.h.state().model.lib();
        let rows = lib.rows.iter().filter(|r| r.title == title);
        rows.map(|r| {
            format!("{} {} {:?}", samehands_config::labels::user_chord(&r.trigger), r.result, r.state)
        })
        .collect()
    }
}

#[test]
fn looking_around_changes_nothing() {
    let mut w = Window::open(NEW_PC, Page::Setup, None);
    assert!(w.sees("Your keyboard works the way Windows sets it up"));
    w.click("Shortcuts");
    assert!(w.sees("Screenshot of an area, ⇧⌘4, Win+Shift+S"));
    w.click_row("Screenshot of an area, ⇧⌘4");
    w.click("Cancel");
    w.click("Setup");
    assert_eq!((w.file(), w.pc().calls.len()), (None, 0));
}

#[test]
fn turning_on_shows_the_steps_first_and_asks_before_a_restart() {
    let mut w = Window::open(NEW_PC, Page::Setup, None);
    w.click("Same Hands");
    assert!(w.pc().calls.is_empty() && w.sees("Nothing has changed yet"));
    assert!(w.sees("1. Install") && w.sees("2. Turn off Keyboard Manager") && w.sees("3. Restart the PC"));
    assert_eq!(w.step_buttons(), ["Install…"], "one button, for the next step");
    w.click("Install…");
    assert_eq!(w.pc().calls, ["turn on"]);

    w.pc().facts =
        Facts { map: MapState::PendingReboot, engine: Some(Mode::Inactive), powertoys: true, ..WORKING };
    w.settle();
    assert!(w.sees("2 steps left") && w.sees("Then Mac shortcuts work") && w.sees("Install, done"));
    assert_eq!(w.step_buttons(), ["Open PowerToys"]);
    w.click("Open PowerToys");
    assert_eq!(w.pc().calls, ["turn on", "powertoys"]);
    w.pc().facts.powertoys = false;
    w.settle();
    assert!(w.sees("One step left") && w.sees("Turn off Keyboard Manager, done"));
    assert_eq!(w.step_buttons(), ["Restart…"]);

    w.click("Restart…");
    w.click("Not now");
    assert_eq!(w.pc().calls.len(), 2);
    w.click("Restart…");
    w.click("Restart now");
    assert_eq!(w.pc().calls, ["turn on", "powertoys", "restart"]);

    w.pc().facts = WORKING;
    w.settle();
    assert!(w.sees("Mac shortcuts work in your apps"));
}

#[test]
fn on_is_only_said_when_the_engine_says_so() {
    let mut w = Window::open(Facts { engine: None, ..WORKING }, Page::Setup, None);
    assert!(w.sees("Not running") && !w.sees("Mac shortcuts work in your apps"));
    w.click("Start it again…");
    assert_eq!(w.pc().calls, ["turn on"]);
}

/// Closed from the tray while a changed key waits for a restart: not the PC has to be started again.
#[test]
fn a_closed_program_is_started_without_a_restart() {
    let mut w = Window::open(CLOSED, Page::Setup, None);
    assert!(w.sees("Not running") && !w.sees("step left") && !w.sees("Restart the PC"));
    assert_eq!(w.step_buttons(), [""; 0]);
    w.click("Start it again…");
    assert_eq!(w.pc().calls, ["turn on"]);
    w.pc().facts = Facts { map: MapState::PendingReboot, ..WORKING };
    w.settle();
    assert!(w.is_on() && w.sees("2. Restart the PC"));
}

#[test]
fn turning_off_asks_first() {
    let mut w = Window::open(WORKING, Page::Setup, None);
    w.click("Same Hands");
    w.click("Cancel");
    assert!(w.pc().calls.is_empty());
    w.click("Same Hands");
    w.click("Turn off…");
    assert_eq!(w.pc().calls, ["turn off"]);

    w.pc().facts = TURNED_OFF;
    w.settle();
    assert!(w.sees("Off after a restart"));
    assert_eq!(w.step_buttons(), ["Restart…"]);
    w.click("Restart…");
    w.click("Restart now");
    assert_eq!(w.pc().calls, ["turn off", "restart"]);
}

#[test]
fn a_refused_admin_prompt_is_told() {
    let mut w = Window::open(NEW_PC, Page::Setup, None);
    w.pc().job = Job::Failed("Windows did not get your permission, so nothing was changed.".into());
    w.settle();
    assert!(w.sees("did not get your permission"));
    w.click("Close this message");
    assert!(!w.sees("did not get your permission"));
}

#[test]
fn a_shortcut_gets_new_keys_and_undo_brings_the_old_ones_back() {
    let mut w = Window::open(WORKING, Page::Shortcuts, None);
    w.click_row("Screenshot of an area, ⇧⌘4");
    w.click("Press new keys");
    assert!(w.pc().recording && w.sees("Press the keys you want"));
    w.press("shift+cmd+2");
    w.click("Save");
    assert_eq!(w.row("Screenshot of an area")[0], "⇧⌘2 Win+Shift+S On");
    assert!(w.file().unwrap().contains("screenshot.region") && w.sees("Saved ⇧⌘2."));
    w.click("Undo");
    assert_eq!(w.row("Screenshot of an area")[0], "⇧⌘4 Win+Shift+S On");
}

#[test]
fn a_clash_is_told_before_saving_and_impossible_keys_cannot_be_saved() {
    let mut w = Window::open(WORKING, Page::Shortcuts, None);
    w.click_row("Screenshot of an area, ⇧⌘4");
    w.click("Press new keys");
    w.press("cmd+t");
    assert!(w.sees("⌘T is “New tab” now. Your shortcut replaces it."));
    w.click("Press new keys");
    w.press("k");
    assert!(w.sees("needed for typing"));
    w.click("Save");
    assert_eq!(w.file(), None);
}

#[test]
fn a_shortcut_can_be_switched_off_on_and_moved_back() {
    let mut w = Window::open(WORKING, Page::Shortcuts, None);
    w.click_row("Hide the app, ⌘H");
    w.click("Turn off");
    assert!(w.row("Hide the app")[0].ends_with("Off"));
    w.click("Changed by me");
    w.click_row("Hide the app, ⌘H, Off");
    assert!(!w.sees("Undo my change"), "the same as Turn on");
    let before = w.file();
    w.click("Save");
    assert_eq!(w.file(), before, "nothing changed, nothing to save");
    w.click("Turn on");
    assert!(w.row("Hide the app")[0].ends_with("On"));
}

#[test]
fn a_new_shortcut_presses_a_windows_shortcut_in_one_open_app() {
    let mut w = Window::open(WORKING, Page::Shortcuts, None);
    w.click("Add a shortcut");
    w.press("ctrl+cmd+j");
    w.click("Press a Windows shortcut instead");
    w.press("win+shift+t");
    assert!(w.sees("Press Win+Shift+T"));
    w.click("Where it works: Everywhere");
    w.click("微信 Notion");
    w.click("Save");
    let file = w.file().unwrap();
    assert!(file.contains("notion.exe") && file.contains("[app.notion.bind]"), "{file}");
    assert_eq!(w.row("Press Win+Shift+T"), ["⌃⌘J Win+Shift+T On"]);
}

#[test]
fn what_a_shortcut_does_is_picked_from_a_list() {
    let mut w = Window::open(WORKING, Page::Shortcuts, None);
    w.click_row("Hide the app, ⌘H");
    w.click("Choose something else");
    w.click("Show the desktop");
    w.click("Save");
    assert!(w.row("Show the desktop").contains(&"⌘H Win+D On".to_string()));
}

#[test]
fn recording_ends_when_another_window_is_used() {
    let mut w = Window::open(WORKING, Page::Shortcuts, None);
    w.click("Add a shortcut");
    assert!(w.pc().recording);
    w.h.input_mut().focused = false;
    w.settle();
    assert!(!w.pc().recording && !w.sees("Press the keys you want"));
}

#[test]
fn search_and_the_app_filter_narrow_the_list() {
    let mut w = Window::open(WORKING, Page::Shortcuts, None);
    w.h.get_by_label("Search shortcuts").focus();
    w.settle();
    w.h.get_by_label("Search shortcuts").type_text("Win+Shift+S");
    w.settle();
    assert!(w.sees("Screenshot of an area, ⇧⌘4") && !w.sees("New tab, ⌘T"));
    w.h.get_by_label("Search shortcuts").type_text("zzz");
    w.settle();
    assert!(w.sees("No shortcut matches"));
}

#[test]
fn your_own_shortcuts_come_first() {
    let file =
        "version = 1\n[bind]\n\"shift+cmd+v\" = \"edit.paste_plain\"\n\"opt+shift+cmd+v\" = \"block\"\n";
    let w = Window::open(WORKING, Page::Shortcuts, Some(file));
    let top = |label: &str| w.h.get_by_label(label).rect().top();
    let row = w.h.get_by_label_contains("Paste without formatting, ").rect().top();
    let first_subject =
        w.h.query_all_by_role(eframe::egui::accesskit::Role::Heading)
            .filter(|n| n.accesskit_node().label().is_some_and(|l| l != "Your changes" && l != "On"))
            .map(|n| n.rect().top())
            .fold(f32::MAX, f32::min);
    assert!(
        top("Your changes") < row && row < first_subject,
        "{} {row} {first_subject}",
        top("Your changes")
    );
}

#[test]
fn a_category_folds_and_a_search_looks_inside_it() {
    let file = "version = 1\n[bind]\n\"shift+cmd+v\" = \"edit.paste_plain\"\n";
    use eframe::egui::{Key, Modifiers};
    let mut w = Window::open(WORKING, Page::Shortcuts, Some(file));
    let screenshot = "Screenshot of an area, ⇧⌘4";
    let open = |w: &Window, name: &str| w.h.get_by_label(name).accesskit_node().data().is_expanded();
    assert_eq!((w.sees(screenshot), open(&w, "Screenshots")), (true, Some(true)));

    w.click("Screenshots");
    assert_eq!((w.sees(screenshot), open(&w, "Screenshots")), (false, Some(false)));
    assert!(w.sees("New tab, ⌘T"), "the others stay open");
    w.click("Your changes");
    assert!(!w.sees("Paste without formatting, ⇧⌘V"));

    // What is searched for must not hide in a folded category.
    w.h.get_by_label("Search shortcuts").focus();
    w.settle();
    w.h.get_by_label("Search shortcuts").type_text("Win+Shift+S");
    w.settle();
    assert_eq!((w.sees(screenshot), open(&w, "Screenshots")), (true, None));
    w.h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    w.h.key_press(Key::Backspace);
    w.settle();
    assert!(!w.sees(screenshot), "folded as before");
    w.click("Screenshots");
    assert!(w.sees(screenshot));
    assert_eq!(w.file().as_deref(), Some(file), "looking around changes nothing");
}

/// The mouse, the keyboard and a screen reader (which asks to expand or collapse, never to click).
#[test]
fn a_category_folds_in_every_way() {
    use eframe::egui::accesskit::{Action, ActionRequest, TreeId};
    use eframe::egui::{Event, Key};
    let mut w = Window::open(WORKING, Page::Shortcuts, None);
    let open = |w: &Window| w.sees("Screenshot of an area, ⇧⌘4");
    let ask = |w: &mut Window, action| {
        let target_node = w.h.get_by_label("Screenshots").accesskit_node().locate().0;
        let request = ActionRequest { action, target_tree: TreeId::ROOT, target_node, data: None };
        w.h.event(Event::AccessKitActionRequest(request));
        w.settle();
    };
    ask(&mut w, Action::Expand);
    assert!(open(&w), "it is open already");
    ask(&mut w, Action::Collapse);
    assert!(!open(&w));
    ask(&mut w, Action::Collapse);
    assert!(!open(&w), "it is folded already");
    ask(&mut w, Action::Expand);
    assert!(open(&w));

    w.h.get_by_label("Screenshots").scroll_to_me();
    w.settle();
    w.h.get_by_label("Screenshots").click();
    w.settle();
    assert!(!open(&w), "the mouse");
    w.h.get_by_label("Screenshots").focus();
    w.settle();
    w.h.key_press(Key::Enter);
    w.settle();
    assert!(open(&w), "the keyboard");
}

#[test]
fn without_changes_there_is_no_group_for_them() {
    let w = Window::open(WORKING, Page::Shortcuts, Some("version = 1\n"));
    assert!(!w.sees("Your changes"));
}

#[test]
fn the_windows_key_can_be_any_key_offered() {
    let keys = [
        ("Caps Lock key: Caps Lock", Key::CapsLock),
        ("Left ⌃: Control", Key::ControlLeft),
        ("Left ⌥: Option (Alt)", Key::AltLeft),
        ("Left ⌘: Shortcuts", Key::MetaLeft),
        ("Right ⌥: Option (Alt)", Key::AltRight),
        ("Right ⌃: Same as ⌘", Key::ControlRight),
    ];
    for (label, key) in keys {
        let mut w = Window::open(WORKING, Page::Setup, None);
        let before = w.pc().wanted.clone();
        w.click(label);
        assert_eq!(w.h.state().model.lib().windows_keys, [key], "{label}");
        assert!(w.sees("Saved."), "{label}");
        // The host learns which keyboard map is needed now, so that "On" turns into steps.
        assert_ne!(w.pc().wanted, before, "{label}");
        w.click("Right ⌘: Shortcuts");
        assert_eq!(w.h.state().model.lib().windows_keys, [Key::MetaRight]);
        assert_eq!(w.pc().wanted, before, "{label}");
    }
}

#[test]
fn mac_shortcuts_can_stay_on_the_left() {
    let file = "version = 1\n# mine\n[bind]\n\"cmd+e\" = \"block\"\n";
    let mut w = Window::open(WORKING, Page::Setup, Some(file));
    let before = w.pc().wanted.clone();
    assert!(w.sees("Where Mac shortcuts work"));
    assert!(w.sees("Right ⌥: Option (Alt)") && w.sees("Right ⌃: Same as ⌘"));
    w.click("Left side only");
    assert_eq!(w.h.state().model.lib().sides, Some(Sides::LeftOnly));
    for label in ["Left ⌘: Shortcuts", "Right ⌘: Windows key", "Right ⌥: Alt", "Right ⌃: Ctrl"] {
        assert!(w.h.query_by_label(label).is_some(), "{label}");
    }
    // Right ⌘ is a plain Windows key now, so "no Windows key" is not on offer.
    assert!(!w.sees("No Windows key"));
    // Right ⌃ needs another keyboard map: the switch on top asks for the step.
    assert_ne!(w.pc().wanted, before);
    w.click("Both sides");
    assert_eq!(w.h.state().model.lib().sides, Some(Sides::Both));
    assert_eq!(w.pc().wanted, before);
    assert_eq!(w.file().as_deref(), Some(file));
}

/// Another key needs the admin step and a Restart; the shortcuts go on working meanwhile.
#[test]
fn a_changed_key_does_not_sound_like_a_new_installation() {
    let changed = Facts { map_written: false, ..WORKING };
    let mut w = Window::open(changed, Page::Setup, None);
    assert!(w.is_on() && !w.sees("steps left") && !w.sees("Install"));
    assert!(w.sees("1. Allow the change") && w.sees("2. Restart the PC"));
    assert_eq!(w.step_buttons(), ["Allow…"]);
    w.click("Allow…");
    assert_eq!(w.pc().calls, ["turn on"]);
    let w = Window::open(Facts { map: MapState::PendingReboot, ..WORKING }, Page::Setup, None);
    assert!(w.is_on() && !w.sees("One step left") && w.sees("Allow the change, done"));
    assert_eq!(w.step_buttons(), ["Restart…"]);
    let new = Facts { map: MapState::PendingReboot, engine: Some(Mode::Inactive), ..WORKING };
    let w = Window::open(new, Page::Setup, None);
    assert!(!w.is_on() && w.sees("One step left") && w.sees("Then Mac shortcuts work"));
}

/// A Restart that is still to come is for the changed key alone: what is saved now works now.
#[test]
fn a_saved_change_says_whether_it_works_yet() {
    let waiting = Facts { map: MapState::PendingReboot, ..WORKING };
    for (facts, works) in [(WORKING, true), (waiting, true), (NEW_PC, false)] {
        let mut w = Window::open(facts, Page::Terminals, None);
        w.click("Windows Terminal");
        assert!(w.sees("“Windows Terminal” is off"), "{facts:?}");
        assert_eq!(w.sees("Same Hands itself is not on yet"), !works, "{facts:?}");
    }
}

/// Settings for this keyboard and these shortcuts, with a shortcut of the user's own.
fn mix(keyboard: &str, shortcuts: &str) -> String {
    format!(
        "version = 1\n[profile]\nkeyboard = \"{keyboard}\"\nshortcuts = \"{shortcuts}\"\n\
         [bind]\n\"shift+cmd+v\" = \"edit.paste_plain\"\n"
    )
}

#[test]
fn both_keyboards_and_both_kinds_of_shortcuts_can_be_chosen() {
    let mut w = Window::open(NEW_PC, Page::Setup, None);
    let now = |w: &Window| {
        let lib = w.h.state().model.lib();
        (lib.keyboard.id.clone(), lib.habits)
    };
    assert_eq!(w.says("Mac keyboard"), "Connected by cable");
    for (choice, is) in [
        ("Windows shortcuts", ("apple", Convention::Win)),
        ("Windows keyboard", ("pc", Convention::Win)),
        ("Mac shortcuts", ("pc", Convention::Mac)),
        ("Mac keyboard", ("apple", Convention::Mac)),
    ] {
        w.click(choice);
        assert_eq!(now(&w), (is.0.to_string(), is.1), "{choice}");
        assert!(w.sees("Saved."), "{choice}");
        // The host learns what this PC needs now.
        let lib = w.h.state().model.lib();
        let wanted = Wanted::new(&lib.map, lib.habits == Convention::Mac);
        assert_eq!(w.pc().wanted, wanted, "{choice}");
        // It was connected all the time.
        assert_eq!(w.says("Mac keyboard"), "Connected by cable");
    }
    w.click("Undo");
    assert_eq!(now(&w), ("pc".to_string(), Convention::Mac));
}

#[test]
fn a_windows_keyboard_with_windows_shortcuts_needs_nothing() {
    let file = mix("pc", "windows");
    let mut w = Window::open(NEW_PC, Page::Setup, Some(&file));
    assert!(w.sees("Nothing to set up"));
    // Neither a switch nor questions about other keyboards and shortcuts.
    assert!(w.h.query_by_label("Same Hands").is_none());
    assert!(!w.sees("The Windows key") && !w.sees("What the keys do") && !w.sees("shortcuts work"));
    w.click("Windows shortcuts");
    w.click("Windows keyboard");
    assert_eq!((w.file(), w.pc().calls.len()), (Some(file.clone()), 0), "both are chosen already");

    // Where Same Hands is on, or only its keyboard map is left, it has to go.
    let normal_later = "The keys are back to normal after a restart";
    for installed in [true, false] {
        let facts = Facts { map_written: false, installed, ..WORKING };
        let mut w = Window::open(facts, Page::Setup, Some(&file));
        assert!(w.sees("2 steps left") && w.sees("Then the keys are back to normal"));
        assert!(w.sees("1. Turn Same Hands off") && w.sees("2. Restart the PC"));
        w.click("Turn off…");
        assert_eq!(w.pc().calls, ["turn off"]);
        w.pc().facts = Facts { map: MapState::RemovalPending, installed: false, running: false, ..facts };
        w.h.run();
        assert!(w.sees("Off after a restart") && !w.sees("steps left"));
        w.pc().facts.map = MapState::NotInstalled;
        w.h.run();
        assert!(w.sees("Nothing to set up"));
    }
    let mut w = Window::open(Facts { map_written: false, ..WORKING }, Page::Setup, Some(&file));
    w.click("Same Hands");
    assert!(w.sees(normal_later), "the switch does the same");
    let mut w = Window::open(WORKING, Page::Setup, Some(&file));
    assert!(w.sees("leave nothing to change"));
    w.click("Same Hands");
    assert!(w.sees("nothing changes for your keys") && !w.sees(normal_later));
    w.click("Turn off…");
    assert_eq!(w.pc().calls, ["turn off"]);
}

#[test]
fn the_steps_are_gone_when_nothing_is_needed_any_more() {
    let removed = Facts { map: MapState::RemovalPending, installed: false, running: false, ..WORKING };
    for facts in [NEW_PC, Facts { map_written: false, ..removed }] {
        let mut w = Window::open(facts, Page::Setup, Some(&mix("pc", "mac")));
        w.click("Same Hands");
        assert!(w.sees("Restart the PC"), "{facts:?}");
        w.click("Windows shortcuts");
        assert!(!w.sees("Restart the PC") && w.h.query_by_label("Same Hands").is_none(), "{facts:?}");
    }
    // PowerToys was in the way of the Mac shortcuts only.
    let mut w = Window::open(NEW_PC, Page::Setup, None);
    w.click("Same Hands");
    assert!(w.sees("Keyboard Manager"));
    w.click("Windows shortcuts");
    assert!(w.sees("Restart the PC") && !w.sees("Keyboard Manager"));
}

#[test]
fn a_mac_keyboard_with_windows_shortcuts_shows_what_its_keys_do() {
    let file = mix("apple", "windows");
    let mut w = Window::open(NEW_PC, Page::Setup, Some(&file));
    for label in [
        "Left ⌃: Ctrl",
        "Left ⌥: Windows key",
        "Left ⌘: Alt",
        "Right ⌘: Alt",
        "Right ⌥: Windows key",
        "Right ⌃: Ctrl",
    ] {
        assert!(w.h.query_by_label(label).is_some(), "{label}");
    }
    // Choices that are about Mac shortcuts.
    assert!(!w.sees("Click") && !w.sees("Both sides") && !w.sees("Caps Lock") && !w.sees("Command"));
    w.click("Same Hands");
    assert!(w.says("Install…").contains("gives the keys their new places") && !w.sees("Keyboard Manager"));
    w.click("Install…");
    assert_eq!(w.pc().calls, ["turn on"]);
    assert_eq!(w.file().as_deref(), Some(file.as_str()));
}

/// ⌘ in the place it has on a Mac keyboard, or on the Windows key: the user decides.
#[test]
fn a_windows_keyboard_with_mac_shortcuts_lets_the_user_choose_the_command_key() {
    let file = mix("pc", "mac");
    let mut w = Window::open(WORKING, Page::Setup, Some(&file));
    assert!(w.sees("The Command key") && !w.sees("No Windows key") && !w.sees("Both sides"));
    assert_eq!(w.says("Mac layout"), "Alt is ⌘, the Windows key is ⌥");
    assert_eq!(w.says("Windows layout"), "The Windows key is ⌘, Alt is ⌥");
    let shows = |w: &Window, command: &str, option: &str| {
        for label in [
            "Left Ctrl: Control",
            &format!("{command}: Command"),
            &format!("{option}: Option (Alt)"),
            "Right Alt: Option (Alt)",
            "Right Win: Windows key",
            "Right Ctrl: Command",
        ] {
            assert!(w.h.query_by_label(label).is_some(), "{label}");
        }
        assert_eq!(w.says("Windows keyboard"), format!("{command} works as ⌘"));
    };
    shows(&w, "Left Alt", "Left Win");
    let before = w.pc().wanted.clone();
    w.click("Windows layout");
    shows(&w, "Left Win", "Left Alt");
    assert!(w.sees("Saved.") && w.sees("Undo"));
    // The host learns which keyboard map is needed now, so that "On" turns into steps.
    assert_ne!(w.pc().wanted, before);
    w.click("Mac layout");
    shows(&w, "Left Alt", "Left Win");
    assert_eq!((w.file(), w.pc().wanted.clone()), (Some(file), before));
    w.click("Shortcuts");
    assert!(w.sees("Screenshot of an area, ⇧⌘4") && w.sees("Add a shortcut"));
}

#[test]
fn the_first_step_names_the_key_that_is_command() {
    for (layout, key) in [("Mac layout", "left Alt"), ("Windows layout", "left Win")] {
        let mut w = Window::open(NEW_PC, Page::Setup, Some(&mix("pc", "mac")));
        w.click(layout);
        w.click("Same Hands");
        let more = w.says("Install…");
        assert!(more.contains(&format!("makes {key} a Control key")) && !more.contains("⌘"), "{more}");
    }
}

/// Without ⌘ no Mac shortcut works, so its last key cannot be clicked away.
#[test]
fn the_last_command_key_is_not_on_offer_as_the_windows_key() {
    let offered = |w: &Window, label: &str| {
        let key = w.h.get_by_label(label);
        assert_eq!(key.accesskit_node().role(), Aria::RadioButton, "{label}");
        !key.accesskit_node().is_disabled()
    };
    let mut w = Window::open(WORKING, Page::Setup, Some(&mix("pc", "mac")));
    assert!(w.sees("If your keyboard has none on the right"));
    assert!(!offered(&w, "Left Alt: Command") && offered(&w, "Left Win: Option (Alt)"));
    // High enough to show the key, so that the mouse can get to it.
    w.h.set_size([1040.0, 1400.0].into());
    w.settle();
    w.h.get_by_label("Left Alt: Command").hover();
    w.settle();
    assert!(w.sees("Mac shortcuts need this key."));
    w.click("Caps Lock key: Caps Lock");
    assert_eq!(w.h.state().model.lib().windows_keys, [Key::CapsLock]);
    w.click("Left Win: Option (Alt)");
    assert_eq!(w.h.state().model.lib().windows_keys, [Key::MetaLeft]);
    // The other layout needs that key.
    w.click("Windows layout");
    assert_eq!(w.h.state().model.lib().windows_keys, [Key::MetaRight]);
    assert!(!offered(&w, "Left Win: Command") && offered(&w, "Left Alt: Option (Alt)"));

    // With both sides of a Mac keyboard, right ⌘ takes over from left ⌘.
    let mut w = Window::open(WORKING, Page::Setup, None);
    assert!(offered(&w, "Left ⌘: Shortcuts"));
    w.click("Left side only");
    assert!(!offered(&w, "Left ⌘: Shortcuts") && offered(&w, "Left ⌥: Option (Alt)"));
}

/// ⌘ is the Windows key and ⌥ is Alt: Windows does that by itself.
#[test]
fn a_mac_keyboard_can_keep_its_layout_for_windows_shortcuts() {
    let file = mix("apple", "windows");
    let mut w = Window::open(NEW_PC, Page::Setup, Some(&file));
    assert_eq!(w.says("Windows layout"), "⌥ is the Windows key, ⌘ is Alt");
    assert_eq!(w.says("Mac layout"), "⌘ is the Windows key, ⌥ is Alt");
    assert!(w.sees("needs your permission"));
    w.click("Mac layout");
    for label in ["Left ⌥: Alt", "Left ⌘: Windows key", "Right ⌘: Windows key", "Right ⌥: Alt"] {
        assert!(w.h.query_by_label(label).is_some(), "{label}");
    }
    assert!(
        w.sees("Nothing to set up") && !w.sees("needs your permission") && !w.sees("Windows keyboard work")
    );
    w.click("Windows layout");
    assert_eq!(w.file(), Some(file));
}

/// The page below does not jump when a step is done, and nothing on the line covers its neighbor.
#[test]
fn the_top_is_one_line_in_every_state() {
    let mut page: Option<f32> = None;
    let mut headlines = BTreeSet::new();
    let mut look = |w: &mut Window, state: &str| {
        for width in [1040.0, 860.0] {
            w.resize(width);
            let state = format!("{width} {state}");
            let below = w.rect("Setup").top();
            assert!((below - *page.get_or_insert(below)).abs() < 0.5, "{below} {page:?} {state}");

            let line = w.above(below);
            let stacked = |x: f32| line.iter().filter(|(_, r)| r.left() == x).count() == 2;
            let (text, beside): (Vec<_>, Vec<_>) = line.iter().partition(|(_, r)| stacked(r.left()));
            assert_eq!(text.len(), 2, "headline and explanation: {line:?} {state}");
            headlines.insert(text[0].0.clone());
            let middle = text[0].1.union(text[1].1).center().y;
            for (name, r) in beside {
                assert!((r.center().y - middle).abs() < 1.0, "{name} {r:?} is not at {middle}: {state}");
            }
            for (i, (name, r)) in line.iter().enumerate() {
                assert!(r.left() >= 0.0 && r.right() <= width - 20.0, "{name} {r:?} {state}");
                for (other, o) in &line[i + 1..] {
                    let both = r.intersect(*o);
                    let covered = both.width() > 0.5 && both.height() > 0.5;
                    assert!(!covered, "{name} {r:?} and {other} {o:?}: {state}");
                }
            }
        }
    };
    for facts in STATES {
        for (keyboard, shortcuts) in
            [("apple", "mac"), ("apple", "windows"), ("pc", "mac"), ("pc", "windows")]
        {
            let state = format!("{keyboard} {shortcuts} {facts:?}");
            let mut w = Window::open(facts, Page::Setup, Some(&mix(keyboard, shortcuts)));
            look(&mut w, &state);
            if !facts.installed && w.h.query_by_label("Same Hands").is_some() {
                w.click("Same Hands");
                look(&mut w, &format!("to be turned on, {state}"));
            }
            w.pc().job = Job::Running;
            look(&mut w, &format!("working, {state}"));
        }
    }
    let all = [
        "2 steps left",
        "Let’s turn it on",
        "Not running",
        "Nothing to set up",
        "Off",
        "Off after a restart",
        "On",
        "One step left",
        "Paused",
        "Working…",
    ];
    assert_eq!(headlines.iter().map(String::as_str).collect::<Vec<_>>(), all);
}

/// In a narrow window only the next step keeps its name; the others are their marks.
#[test]
fn the_next_step_always_shows_its_name() {
    let facts = Facts { powertoys: true, engine: Some(Mode::Inactive), ..WORKING };
    let mut w = Window::open(facts, Page::Setup, None);
    let next = w.rect("2. Turn off Keyboard Manager");
    assert!(w.rect("Install, done").width() > 50.0 && w.rect("Restart the PC, done").width() > 90.0);
    w.resize(860.0);
    assert_eq!(w.rect("2. Turn off Keyboard Manager").size(), next.size());
    assert!(w.rect("Install, done").width() < 30.0 && w.rect("Restart the PC, done").width() < 30.0);
}

/// Nobody who is used to Windows shortcuts is told about Mac shortcuts.
#[test]
fn every_state_speaks_of_the_chosen_shortcuts() {
    for facts in STATES {
        for (keyboard, shortcuts) in
            [("apple", "windows"), ("pc", "windows"), ("apple", "mac"), ("pc", "mac")]
        {
            let mut w = Window::open(facts, Page::Setup, Some(&mix(keyboard, shortcuts)));
            // The switch asks before it turns off, and shows the steps before it turns on.
            if w.h.query_by_label("Same Hands").is_some() {
                w.click("Same Hands");
            }
            let told = w.h.query_all_by_label_contains("Mac shortcuts").count();
            let choice = 1;
            let buttons = w.h.query_all_by(|n| n.role() == Aria::Button);
            let more: String = buttons.filter_map(|n| n.accesskit_node().description()).collect();
            if shortcuts == "windows" {
                assert_eq!(told, choice, "{keyboard} {facts:?}");
                assert!(
                    !more.contains("Control key") && !more.contains("Mac"),
                    "{keyboard} {facts:?}: {more}"
                );
            }
            if keyboard == "pc" {
                assert!(!w.sees("⌥ and ⌘") && !more.contains("⌘"), "{shortcuts} {facts:?}: {more}");
            }
        }
    }
}

#[test]
fn windows_shortcuts_have_no_list() {
    let file = mix("apple", "windows");
    let mut w = Window::open(WORKING, Page::Shortcuts, Some(&file));
    assert!(w.sees("Your own Mac shortcuts are kept"));
    assert!(!w.sees("Paste without formatting") && !w.sees("Add a shortcut") && !w.sees("Any app"));
    w.click("Setup");
    w.click("Mac shortcuts");
    w.click("Shortcuts");
    assert!(w.sees("Paste without formatting, ⇧⌘V") && w.sees("Add a shortcut"));
}

/// Nothing is translated, so the switches would do nothing and every row would say the same.
#[test]
fn windows_shortcuts_leave_nothing_to_set_for_terminals() {
    let file = KIRO.replace("version = 1\n", "version = 1\n[profile]\nshortcuts = \"windows\"\n");
    let mut w = Window::open(WORKING, Page::Terminals, Some(&file));
    assert!(w.sees("nothing to set here") && w.sees("The list is kept"));
    for gone in ["Windows Terminal", "Kiro", "Where this does not work", "Add a terminal"] {
        assert!(!w.sees(gone), "{gone}");
    }
    w.click("Setup");
    w.click("Mac shortcuts");
    w.click("Terminals");
    assert!(w.sees("Kiro: terminal, ⌘C presses Ctrl+Insert") && w.sees("Add a terminal"));
}

#[test]
fn the_computer_is_what_was_detected() {
    let mut w = Window::open(NEW_PC, Page::Setup, None);
    assert_eq!(w.says("Windows 11"), "Detected, supported");
    for other in ["Mac", "Linux"] {
        assert_eq!(w.says(other), "Not detected");
        assert!(w.h.get_by_label(other).accesskit_node().is_disabled(), "{other} is not a choice");
    }
    w.pc().build = 19045;
    w.settle();
    assert_eq!(w.says("Windows 10"), "Detected, not tested");
}

/// The engine works while a key waits for the restart, so what was saved is in force.
#[test]
fn saved_does_not_sound_as_if_nothing_worked() {
    let note = "Same Hands itself is not on yet";
    for (facts, off) in [
        (WORKING, false),
        (Facts { map: MapState::PendingReboot, ..WORKING }, false),
        (Facts { map: MapState::PendingReboot, engine: Some(Mode::Inactive), ..WORKING }, true),
        (NEW_PC, true),
    ] {
        let mut w = Window::open(facts, Page::Setup, None);
        w.click("Left ⌃: Control");
        assert!(w.sees("Saved."));
        assert_eq!(w.sees(note), off, "{facts:?}");
    }
    let mut w = Window::open(NEW_PC, Page::Setup, Some(&mix("pc", "mac")));
    w.click("Windows shortcuts");
    assert!(w.sees("Saved.") && !w.sees(note), "nothing needs to be on");
}

#[test]
fn a_mix_from_the_file_is_neither_layout() {
    for (keyboard, shortcuts, table) in [("pc", "mac", "mac"), ("apple", "windows", "win")] {
        let rows = format!("[keyboard.{keyboard}.roles.{table}]\nMetaLeft = \"none\"\nAltLeft = \"none\"\n");
        let file = format!("{}{rows}", mix(keyboard, shortcuts));
        let mut w = Window::open(WORKING, Page::Setup, Some(&file));
        assert!(w.sees("Your settings file has a mix of its own"), "{keyboard}");
        w.click("Mac layout");
        assert!(!w.sees("Your settings file has a mix of its own"), "{keyboard}");
    }
}

#[test]
fn a_mix_from_the_file_is_neither_side() {
    let file = "version = 1\n[keyboard.apple.roles.mac]\nAltRight = \"none\"\n";
    let mut w = Window::open(WORKING, Page::Setup, Some(file));
    assert!(w.sees("Your settings file has a mix of its own"));
    w.click("Both sides");
    assert_eq!(w.h.state().model.lib().sides, Some(Sides::Both));
    assert!(!w.sees("Your settings file has a mix of its own"));
}

#[test]
fn a_broken_file_is_shown_and_left_alone() {
    let bad = "version = 1\n[bind\n";
    let mut w = Window::open(WORKING, Page::Shortcuts, Some(bad));
    assert!(w.sees("Your settings file has an error") && w.sees("line 2"));
    w.click_row("Hide the app, ⌘H");
    w.click("Open the file");
    assert_eq!(w.pc().calls, ["editor"]);
    assert_eq!(w.file().as_deref(), Some(bad));
}

#[test]
fn terminals_keep_control_c() {
    let mut w = Window::open(WORKING, Page::Shortcuts, None);
    let lib = w.h.state().model.lib();
    let r = lib.rows.iter().find(|r| r.protected).expect("a protected row").clone();
    w.click_row(&format!(
        "{}, {}, {}, {}",
        r.title,
        samehands_config::labels::user_chord(&r.trigger),
        r.result,
        r.place
    ));
    assert!(w.sees("keeps the app safe") && !w.sees("Press new keys"));
}

#[test]
fn a_line_joins_the_selected_shortcut_to_its_details() {
    let mut w = Window::open(NEW_PC, Page::Shortcuts, None);
    assert!(w.h.state().connection().is_none());
    w.click_row("Screenshot of an area, ⇧⌘4");
    let row = w.h.get_by(|n| n.label().is_some_and(|l| l.starts_with("Screenshot of an area, ⇧⌘4"))).rect();
    let close = w.h.get_by_label("Close").rect();
    let line = w.h.state().connection().expect("a line");
    let (a, b) = (line[0], line[line.len() - 1]);
    assert!(a.distance(row.right_center()) < 2.0, "{a:?} starts at the row {row:?}");
    assert!(b.x > row.right() && (b.y - close.center().y).abs() < 6.0, "{b:?} ends at the details {close:?}");
    w.click("Close");
    assert!(w.h.state().connection().is_none());
    w.click("Add a shortcut");
    assert!(w.h.state().connection().is_none(), "a new shortcut is not in the list yet");
}

#[test]
fn the_list_of_actions_stays_inside_the_details() {
    let mut w = Window::open(NEW_PC, Page::Shortcuts, None);
    w.click_row("Screenshot of an area, ⇧⌘4");
    let ends = |w: &Window| {
        let line = w.h.state().connection().expect("a line");
        (line[0], line[line.len() - 1])
    };
    let before = ends(&w);
    w.click("Choose something else");
    assert_eq!(ends(&w), before, "nothing moves sideways");
}

/// The row in the editor may be gone or do something else: trying again must start from the new state.
#[test]
fn a_change_from_outside_closes_the_editor() {
    let mut w =
        Window::open(WORKING, Page::Shortcuts, Some("version = 1\n[bind]\n\"ctrl+cmd+j\" = \"edit.copy\"\n"));
    w.click_row("Copy, ⌃⌘J");
    w.click("Press new keys");
    w.press("ctrl+cmd+k");
    let theirs = "version = 1\n[bind]\n\"ctrl+cmd+j\" = \"app.quit\" # theirs\n";
    std::fs::write(w.dir.join("samehands.toml"), theirs).unwrap();
    // Saved at once, before the app's own look at the file.
    w.h.get_by_label("Save").click_accesskit();
    w.h.run_steps(2);
    assert!(w.sees("changed by another program"));
    assert!(!w.sees("What it does"), "the editor is closed");
    assert_eq!(w.file().unwrap(), theirs);
}

#[test]
fn apps_samehands_stays_out_of_are_not_offered() {
    let mut w = Window::open(WORKING, Page::Shortcuts, None);
    w.click("Add a shortcut");
    w.press("ctrl+cmd+j");
    w.click("Where it works: Everywhere");
    assert!(w.sees("微信 Notion") && !w.sees("Remote Desktop Connection"));
}

const KIRO: &str = "version = 1\n[app.kiro-terminal]\nname = \"Kiro: terminal\"\ngroups = [\"terminals\", \"app-terminals\", \"literal-control\"]\nmatch.windows = { exe = [\"kiro.exe\"], focus_class = [\"xterm-helper-textarea\"] }\n";

#[test]
fn the_terminals_are_listed_with_what_cannot_work() {
    let mut w = Window::open(WORKING, Page::Setup, None);
    w.click("Terminals");
    for text in [
        "Windows Terminal, ⌘C presses Ctrl+Insert",
        "Orca: terminal, ⌘C presses Ctrl+Shift+C",
        "JetBrains",
        "Zed",
        "web page",
        "remote desktop",
    ] {
        assert!(w.sees(text), "{text}");
    }
    assert!(!w.sees("Added by you") && !w.sees("iTerm2"));
    assert_eq!((w.file(), w.pc().calls.len()), (None, 0));
}

#[test]
fn a_terminal_can_be_switched_off_and_on_again() {
    let mine = "version = 1\n[app.putty.bind]\n\"cmd+j\" = \"block\"\n";
    let mut w = Window::open(WORKING, Page::Terminals, Some(mine));
    w.click("Cursor: terminal");
    assert!(w.file().unwrap().contains("[app.cursor-terminal]\nenabled = false\n"));
    assert!(w.sees("Cursor: terminal, ⌘C presses Ctrl+C"));
    assert!(w.sees("“Cursor: terminal” is off: ⌘C arrives there as Ctrl+C."), "it says what that means");
    w.click("Cursor: terminal");
    assert_eq!(w.file().as_deref(), Some(mine));
    assert!(w.sees("“Cursor: terminal” is on."));
    // The user's own rules for a place go with it.
    w.click("PuTTY");
    assert!(w.sees("Your own shortcuts for it wait until it is on again."));
    w.click("Undo");
    assert_eq!(w.file().as_deref(), Some(mine));
}

#[test]
fn a_terminal_of_the_users_can_copy_with_other_keys_and_be_removed() {
    let mut w = Window::open(WORKING, Page::Terminals, Some(KIRO));
    assert!(w.sees("Added by you") && w.sees("Kiro: terminal, ⌘C presses Ctrl+Insert"));
    w.click("Kiro: terminal copies with Ctrl+Insert");
    w.click("Ctrl+Shift+C");
    assert!(w.sees("Kiro: terminal, ⌘C presses Ctrl+Shift+C"));
    assert!(w.file().unwrap().contains("ctrl-shift-c-terminals"));
    w.click("Remove Kiro: terminal");
    assert_eq!(w.file().as_deref(), Some("version = 1\n"));
    assert!(!w.sees("Added by you"));
    w.click("Undo");
    assert!(w.sees("Kiro: terminal, ⌘C presses Ctrl+Shift+C"));
}

#[test]
fn a_file_with_an_error_leaves_the_terminals_as_they_are() {
    let bad = "version = 1\n[bind\n";
    let mut w = Window::open(WORKING, Page::Terminals, Some(bad));
    w.click("Windows Terminal");
    assert_eq!(w.file().as_deref(), Some(bad));
    assert!(w.h.get_by_label("Add a terminal").accesskit_node().is_disabled());
}

#[test]
fn every_page_scrolls_on_its_own() {
    let mut w = Window::open(WORKING, Page::Terminals, None);
    let top = |w: &Window, label: &str| w.h.get_by_label(label).rect().top();
    let first = top(&w, "Terminal apps");
    w.h.get_by_label("Visual Studio Code: terminal").scroll_to_me();
    w.settle();
    assert!(top(&w, "Terminal apps") < first - 50.0, "it is scrolled");
    for (page, tab, label) in [
        (Page::Shortcuts, "Shortcuts", "Screenshots"),
        (Page::Setup, "Setup", "Your keyboard"),
        (Page::Feedback, "Feedback", "Continue on GitHub"),
    ] {
        w.click(tab);
        assert_eq!(top(&w, label), top(&Window::open(WORKING, page, None), label), "{tab}");
    }
    w.click("Terminals");
    assert!(top(&w, "Terminal apps") < first - 50.0, "it is where the user left it");
}

const XTERM: &str = "xterm-helper-textarea";

#[test]
fn a_terminal_is_added_by_clicking_into_it() {
    let mut w = Window::open(WORKING, Page::Terminals, None);
    w.h.get_by_label("Visual Studio Code: terminal").scroll_to_me();
    w.click("Add a terminal");
    assert!(w.sees("Click into the terminal you want to add") && !w.sees("Kiro"));
    assert!(
        w.pc().watching.as_ref().unwrap().iter().any(|e| e == "chrome.exe"),
        "browsers are left in peace"
    );
    w.click_into("Kiro", XTERM, true);
    w.settle();
    assert!(w.sees("Add the terminal in “Kiro”?") && w.file().is_none());
    w.click("Add");
    let file = w.file().unwrap();
    assert!(file.contains("[app.kiro-terminal]\nname = \"Kiro: terminal\""), "{file}");
    assert!(
        w.sees("“Kiro: terminal” is on the list. If ⌘C does not copy there, choose Ctrl+Shift+C in its row.")
    );
    assert!(w.pc().watching.is_none() && !w.sees("Add the terminal in"));
    let row =
        w.h.query_all_by_label_contains("Kiro: terminal, ⌘C presses Ctrl+Insert").next().unwrap().rect();
    assert!(row.top() > 150.0 && row.bottom() < 720.0, "the new row is in view: {row:?}");
    w.click("Undo");
    assert!(!w.sees("Kiro"));
}

#[test]
fn an_app_gets_a_moment_to_say_where_the_keyboard_is() {
    let mut w = Window::open(WORKING, Page::Terminals, None);
    w.click("Add a terminal");
    // Electron apps start reporting a moment after the first question.
    w.click_into("Kiro", "Chrome_WidgetWin_1", false);
    w.h.run_steps(3);
    assert!(w.sees("Looking at “Kiro”…") && !w.sees("Add the whole window"));
    w.click_into("Kiro", XTERM, true);
    w.h.run_steps(2);
    assert!(w.sees("Add the terminal in “Kiro”?"));
    // Its editor, after that.
    w.click_into("Kiro", "inputarea", true);
    w.settle();
    assert!(w.sees("If “Kiro” has a terminal, click into it now."));
    w.click_into("Rio", "", false);
    w.h.run_steps(2);
    assert!(w.sees("Looking at “Rio”…"), "another app gets its own moment");
}

#[test]
fn a_whole_window_is_added_only_after_a_warning() {
    let mut w = Window::open(WORKING, Page::Terminals, None);
    w.click("Add a terminal");
    w.click_into("PyCharm", "SunAwtFrame", false);
    w.settle();
    assert!(w.sees("Same Hands cannot find the terminal in “PyCharm”"));
    assert!(w.sees("nothing but a terminal: ⌘S, ⌘Z and most other ⌘ keys do nothing"));
    w.click("Cancel");
    assert!(w.file().is_none() && w.pc().watching.is_none() && !w.sees("PyCharm”"));
    w.click("Add a terminal");
    assert!(!w.sees("PyCharm”"), "it starts anew");
    w.click_into("Rio", "", false);
    w.settle();
    w.click("Add the whole window");
    let file = w.file().unwrap();
    assert!(file.contains("[app.rio]") && !file.contains("focus_class"), "{file}");
    assert!(w.sees("Rio, ⌘C presses Ctrl+Insert"));
}

#[test]
fn a_kind_of_terminal_nobody_knows_is_added_as_a_part() {
    let mut w = Window::open(WORKING, Page::Terminals, None);
    w.click("Add a terminal");
    w.click_into("Creator", "Terminal::Widget", false);
    w.settle();
    assert!(w.sees("Is this the terminal in “Creator”?"));
    w.click("Yes, add it");
    assert!(w.file().unwrap().contains("Terminal::Widget"));
}

#[test]
fn what_is_on_the_list_is_not_added_again() {
    let file = "version = 1\n[app.orca-terminal]\nenabled = false\n";
    let mut w = Window::open(WORKING, Page::Terminals, Some(file));
    w.click("Add a terminal");
    w.click_into("Cursor", XTERM, true);
    w.settle();
    assert!(w.sees("“Cursor: terminal” is on the list already"));
    assert!(w.h.query_by_label("Add").is_none() && w.h.query_by_label("Close").is_some());
    w.click_into("Orca", XTERM, true);
    w.settle();
    assert!(w.sees("“Orca: terminal” is on the list, but switched off"));
    w.click("Switch it on");
    assert_eq!(w.file().as_deref(), Some("version = 1\n"));
    assert!(w.sees("“Orca: terminal” is on."));
}

#[test]
fn where_it_cannot_work_there_is_nothing_to_add() {
    let mut w = Window::open(WORKING, Page::Terminals, None);
    w.click("Add a terminal");
    for (name, says) in
        [("Chrome", "Terminals in a web page do not work"), ("mstsc", "“mstsc” gets every key unchanged")]
    {
        w.click_into(name, "", false);
        w.h.run_steps(2);
        assert!(w.sees(says) && w.sees("⌘C arrives there as Ctrl+C"), "{name}");
        assert!(w.h.query_by_label("Add the whole window").is_none(), "{name}");
    }
    w.click("Close");
    assert!(w.file().is_none() && w.pc().watching.is_none());
}

#[test]
fn the_window_comes_back_with_the_answer() {
    use eframe::egui::{Event, Key, Modifiers, PointerButton, pos2};
    let level = |orders: &[ViewportCommand]| -> Vec<WindowLevel> {
        orders
            .iter()
            .filter_map(|o| if let ViewportCommand::WindowLevel(l) = o { Some(*l) } else { None })
            .collect()
    };
    let mut w = Window::open(WORKING, Page::Terminals, None);
    w.click("Add a terminal");
    assert_eq!(level(&w.orders()), [], "it must not cover the terminal before the click");
    w.click_into("Kiro", XTERM, true);
    assert_eq!(level(&w.orders()), [WindowLevel::AlwaysOnTop]);
    // The user comes back with a click anywhere.
    for pressed in [true, false] {
        let (pos, button, modifiers) = (pos2(20.0, 700.0), PointerButton::Primary, Modifiers::NONE);
        w.h.event(Event::PointerButton { pos, button, pressed, modifiers });
    }
    assert_eq!(level(&w.orders()), []);
    assert!(w.sees("Add the terminal in “Kiro”?"));
    w.h.key_down(Key::Escape);
    assert_eq!(level(&w.orders()), [WindowLevel::Normal]);
    assert!(w.file().is_none() && w.pc().watching.is_none() && !w.sees("Kiro"));
}

/// The user puts the window away to get at the terminal behind it. Then only `hidden` is called.
#[test]
fn a_minimized_window_comes_back_for_a_terminal() {
    let mut w = Window::open(WORKING, Page::Terminals, None);
    let ctx = w.h.ctx.clone();
    let back = |w: &mut Window| {
        w.h.state_mut().hidden(&ctx);
        w.orders().contains(&ViewportCommand::Minimized(false))
    };
    w.click_into("Kiro", XTERM, true);
    assert!(!back(&mut w), "nobody asked");
    w.click("Add a terminal");
    // Windows itself brings the next window to the front, whatever it is.
    w.click_into("Chrome", "", false);
    assert!(!back(&mut w));
    w.click_into("Slack", "editor", true);
    assert!(!back(&mut w));
    w.click_into("Kiro", XTERM, true);
    assert!(back(&mut w) && w.sees("Add the terminal in “Kiro”?"));
}

/// What the report says about this PC, as the page shows it.
fn about(state: &str) -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!("Same Hands {version} ({state}) · Windows 11 · Mac keyboard · Mac shortcuts")
}

#[test]
fn feedback_goes_on_in_the_browser() {
    let mut w = Window::open(WORKING, Page::Setup, None);
    w.click("Feedback");
    let send = "Continue on GitHub";
    for nothing in ["", "  \n "] {
        w.write(nothing);
        assert!(w.h.get_by_label(send).accesskit_node().is_disabled(), "{nothing:?}");
    }
    w.write("Paste does nothing in Notion.");
    assert!(w.sees(&about("on")), "the user sees all that goes along");
    assert!(w.pc().pages.is_empty(), "nothing opens by itself");
    assert_eq!(w.copied_by(send), [""; 0]);
    assert_eq!(w.pc().pages, [Issue::new("Paste does nothing in Notion.", &about("on")).page]);
    assert!(w.sees("Send it there"), "it is not sent yet");
    w.click("Setup");
    w.click("Feedback");
    assert_eq!(w.written().unwrap().trim(), "Paste does nothing in Notion.", "so it is still here");
}

#[test]
fn feedback_too_long_for_a_link_goes_over_the_clipboard() {
    let mut w = Window::open(WORKING, Page::Feedback, None);
    w.write("Short.");
    assert!(!w.sees("clipboard"));
    let long = "It goes on.\n".repeat(200);
    w.write(&long);
    assert!(w.sees("clipboard"), "the user knows before the click");
    let button = w.rect("Continue on GitHub");
    assert!(button.bottom() < 500.0, "the button stays in view: {button}");
    let i = Issue::new(&format!("Short.{long}"), &about("on"));
    assert_eq!(w.copied_by("Continue on GitHub"), [i.paste.unwrap()]);
    assert_eq!(w.pc().pages, [i.page]);
}

/// The box shows a few lines of a long text: those with the cursor.
#[test]
fn what_is_written_stays_in_view() {
    let mut w = Window::open(WORKING, Page::Feedback, None);
    let text = |w: &Window| w.h.get_by_role(Aria::MultilineTextInput).rect();
    let shown = text(&w);
    w.write(&"One line of many.\n".repeat(60));
    w.write("The last one.");
    let now = text(&w);
    assert!(now.height() > 2.0 * shown.height(), "{now} is more than {shown}");
    assert!((now.bottom() - shown.bottom()).abs() < 4.0, "the end is at {now}, the box at {shown}");
}

/// Most of what does not work yet only needs its last step.
#[test]
fn feedback_says_whether_same_hands_is_on() {
    let waiting = Facts { map: MapState::PendingReboot, engine: Some(Mode::Inactive), ..WORKING };
    let paused = Facts { engine: Some(Mode::Paused), ..WORKING };
    for (facts, state) in [
        (NEW_PC, "off"),
        (waiting, "one step left"),
        (paused, "paused"),
        (CLOSED, "not running"),
        (TURNED_OFF, "off after a restart"),
    ] {
        let w = Window::open(facts, Page::Feedback, None);
        assert!(w.sees(&about(state)), "{state}");
    }
}

#[test]
fn a_pull_request_and_a_star_are_one_click_away() {
    let mut w = Window::open(WORKING, Page::Feedback, None);
    assert!(w.sees("Pull requests are very welcome"));
    w.click("Show me how");
    w.click("Give it a star");
    let home = "https://github.com/EricWang12/SameHands";
    assert_eq!(w.pc().pages, [format!("{home}/blob/main/CONTRIBUTING.md"), home.to_string()]);
}

#[test]
fn a_browser_that_does_not_open_is_told() {
    let mut w = Window::open(WORKING, Page::Feedback, None);
    w.pc().browser = false;
    w.click("Give it a star");
    assert!(w.sees("There is no browser.") && w.sees("github.com/EricWang12/SameHands"));
}
