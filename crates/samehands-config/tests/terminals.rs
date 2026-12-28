//! The settings app's list of terminals: what is on it, and what a click into a window would add.

use samehands_config::edit::{self, EditError, Op};
use samehands_config::model::Scope;
use samehands_config::shortcuts::{self, Library};
use samehands_config::terminals::{Front, Spot, Terminal};
use samehands_core::Os;

fn apply(text: &str, ops: &[Op]) -> Result<String, EditError> {
    edit::apply(text, ops, Os::Windows)
}

fn library(text: &str) -> Library {
    shortcuts::library(text, Os::Windows)
}

const XTERM: &str = "xterm-helper-textarea";

fn terminal(lib: &Library, id: &str) -> Terminal {
    lib.terminals.iter().find(|t| t.id == id).unwrap_or_else(|| panic!("{id} is not on the list")).clone()
}

/// The list after an edit, which must leave the file without a complaint.
fn after(text: &str, ops: &[Op]) -> (String, Library) {
    let new = apply(text, ops).unwrap_or_else(|e| panic!("{e}\n{ops:?}"));
    let lib = library(&new);
    assert!(lib.problems.is_empty(), "{:?}\n{new}", lib.problems);
    (new, lib)
}

/// A window with the keyboard in `control`.
fn front(name: &str, class: &str, control: &str) -> Front {
    let exe = format!("{}.exe", name.to_lowercase().replace(' ', ""));
    Front { name: name.into(), exe, class: class.into(), control: control.into(), ..Front::default() }
}

/// The same in an app that is built like a web page.
fn page(name: &str, control: &str) -> Front {
    Front { page: true, ..front(name, "Chrome_WidgetWin_1", control) }
}

#[test]
fn the_shipped_terminals_are_listed_with_the_keys_they_copy_with() {
    let lib = library("");
    for (id, inside, copies_with) in [
        ("windows-terminal", false, "Ctrl+Insert"),
        ("conhost", false, "Ctrl+Insert"),
        ("wezterm", false, "Ctrl+Shift+C"),
        ("cursor-terminal", true, "Ctrl+Insert"),
        ("orca-terminal", true, "Ctrl+Shift+C"),
    ] {
        let t = terminal(&lib, id);
        assert_eq!(
            (t.inside, t.copies_with.as_str(), t.on, t.yours),
            (inside, copies_with, true, false),
            "{id}"
        );
    }
    let t = terminal(&lib, "cursor-terminal");
    assert_eq!((t.name.as_str(), t.exes), ("Cursor: terminal", vec!["cursor.exe".to_string()]));
    // Only on a Mac; not a terminal but reads Control itself; an app with a terminal in it.
    for id in ["iterm2", "emacs", "vscode"] {
        assert!(!lib.terminals.iter().any(|t| t.id == id), "{id}");
    }
}

#[test]
fn a_terminal_that_is_off_is_an_app_like_any_other() {
    let own_row = "version = 1\n[app.cursor-terminal.bind]\n\"cmd+j\" = \"block\"\n";
    let (off, lib) = after(own_row, &terminal(&library(own_row), "cursor-terminal").plan_switch(false));
    let t = terminal(&lib, "cursor-terminal");
    assert_eq!((t.on, t.copies_with.as_str(), t.yours), (false, "Ctrl+C", false));
    // Its rules wait with it, also in the list of shortcuts.
    let place = Scope::App("cursor-terminal".into());
    assert!(!lib.places.iter().any(|p| p.scope == place) && !lib.rows.iter().any(|r| r.scope == place));
    let (on, lib) = after(&off, &t.plan_switch(true));
    assert_eq!(on, own_row);
    assert!(terminal(&lib, "cursor-terminal").on && lib.rows.iter().any(|r| r.scope == place));
    // By hand: out of the group, but still described.
    let lib = library("version = 1\n[group.terminals]\nexclude = [\"putty\"]\n");
    assert!(!terminal(&lib, "putty").on);
}

#[test]
fn a_remote_desktop_that_is_off_is_not_left_alone_any_more() {
    let alone = |text: &str| library(text).left_alone.iter().any(|e| e == "mstsc.exe");
    assert!(alone("version = 1\n") && !alone("version = 1\n[app.mstsc]\nenabled = false\n"));
}

#[test]
fn what_the_user_put_on_the_list_is_theirs() {
    let lib = library(
        "version = 1\n[app.rio]\nname = \"Rio\"\ngroups = [\"terminals\"]\nmatch.windows = { exe = [\"rio.exe\"] }\n[app.vscode]\ngroups = [\"terminals\"]\n[app.putty]\nname = \"My PuTTY\"\n[group.terminals]\nadd = [\"explorer\"]\n",
    );
    for id in ["rio", "vscode", "explorer"] {
        assert!(terminal(&lib, id).yours && terminal(&lib, id).on, "{id}");
    }
    let t = terminal(&lib, "putty");
    assert_eq!((t.name.as_str(), t.yours), ("My PuTTY", false));
}

/// Built in for other systems only: here it is one more app, and who adds it can take it back.
#[test]
fn a_terminal_known_elsewhere_can_be_added_here() {
    let (text, lib) = after("version = 1\n", &library("").plan_terminal(&front("Ghostty", "Ghostty", "")));
    let ghostty = |lib: &Library| lib.terminals.iter().find(|t| t.name == "Ghostty").cloned();
    let t = ghostty(&lib).unwrap();
    assert_eq!((t.yours, t.copies_with.as_str()), (true, "Ctrl+Insert"), "{text}");
    assert_eq!(ghostty(&after(&text, &t.plan_remove()).1), None, "{text}");
    // Also from before it was built in, under the same id.
    let old = text.replace(&t.id, "ghostty");
    let t = terminal(&library(&old), "ghostty");
    assert_eq!((t.yours, t.copies_with.as_str()), (true, "Ctrl+Insert"), "{old}");
    assert_eq!(ghostty(&after(&old, &t.plan_remove()).1), None, "{old}");
}

#[test]
fn the_keys_shown_are_what_really_happens() {
    let c = |row: &str| {
        let text = format!("version = 1\n[app.putty.bind]\n\"cmd+c\" = {row}\n");
        terminal(&library(&text), "putty").copies_with
    };
    assert_eq!(c("{ send = \"windows:ctrl+f5\" }"), "Ctrl+F5");
    assert_eq!(c("\"block\""), "Nothing");
}

#[test]
fn a_click_into_a_window_tells_what_could_be_added() {
    let lib = library("");
    let listed = |id: &str| Spot::Listed(id.into());
    for (f, spot) in [
        // On the list by its program file, by its window, by the control with the keyboard.
        (
            front("WindowsTerminal", "CASCADIA_HOSTING_WINDOW_CLASS", "TermControl"),
            listed("windows-terminal"),
        ),
        (front("powershell", "ConsoleWindowClass", "ConsoleWindowClass"), listed("conhost")),
        (page("Cursor", XTERM), listed("cursor-terminal")),
        // Its editor: the terminal beside it is on the list.
        (page("Cursor", "inputarea"), listed("cursor-terminal")),
        // Like Cursor's, but in an app nobody described.
        (page("Kiro", &format!("one {XTERM} two")), Spot::Terminal),
        (page("Kiro", "inputarea"), Spot::Whole),
        // A control with a type of its own.
        (front("Qt Creator", "Qt6QWindowIcon", "Terminal::TerminalWidget"), Spot::Part),
        // Apps that draw everything themselves.
        (front("idea64", "SunAwtFrame", "SunAwtFrame"), Spot::Whole),
        (front("Zed", "Zed::Window", ""), Spot::Whole),
        // Controls whose names are made up anew at every start: they would never be found again.
        (
            front(
                "Tool",
                "WindowsForms10.Window.8.app.0.141b42a_r6_ad1",
                "WindowsForms10.EDIT.app.0.141b42a_r6_ad1",
            ),
            Spot::Whole,
        ),
        (front("Old Shell", "OldShell", "Afx:00400000:b:00010003:00000006:00000000"), Spot::Whole),
        (front("Old Shell", "OldShell", "TTerminal32"), Spot::Part),
        // Never.
        (page("Chrome", XTERM), Spot::Page),
        (page("Chrome", ""), Spot::Page),
        (Front { browser: true, ..page("Vivaldi", XTERM) }, Spot::Page),
        (front("mstsc", "TscShellContainerClass", "IHWindowClass"), Spot::Remote),
    ] {
        assert_eq!(lib.spot(&f), spot, "{f:?}");
    }
}

#[test]
fn a_terminal_in_an_app_is_added_without_the_rest_of_the_app() {
    let f = page("Kiro", XTERM);
    let (text, lib) = after("version = 1\n", &library("").plan_terminal(&f));
    let t = terminal(&lib, "kiro-terminal");
    assert_eq!((t.name.as_str(), t.copies_with.as_str()), ("Kiro: terminal", "Ctrl+Insert"));
    assert!(t.inside && t.on && t.yours);
    assert_eq!(lib.spot(&f), Spot::Listed("kiro-terminal".into()));
    // It copies with other keys.
    let (other, lib) = after(&text, &t.plan_copy(true));
    assert_eq!(terminal(&lib, "kiro-terminal").copies_with, "Ctrl+Shift+C");
    assert_eq!(after(&other, &t.plan_copy(false)).0, text);
    // Off it stays on the list; removed it leaves no trace, off or on.
    let (off, lib) = after(&text, &t.plan_switch(false));
    assert!(!terminal(&lib, "kiro-terminal").on && terminal(&lib, "kiro-terminal").yours);
    for now in [text, off, other] {
        assert_eq!(after(&now, &t.plan_remove()).0, "version = 1\n");
    }
}

#[test]
fn a_part_of_a_window_is_added_by_its_own_kind_of_control() {
    let f = front("Qt Creator", "Qt6QWindowIcon", "Terminal::TerminalWidget");
    let (_, lib) = after("version = 1\n", &library("").plan_terminal(&f));
    assert!(terminal(&lib, "qtcreator-terminal").inside);
    assert_eq!(lib.spot(&f), Spot::Listed("qtcreator-terminal".into()));
    // Where nothing tells the parts apart, it is the whole window.
    let f = page("Kiro", "inputarea");
    let (_, lib) = after("version = 1\n", &library("").plan_terminal(&f));
    let t = terminal(&lib, "kiro");
    assert_eq!((t.name.as_str(), t.inside), ("Kiro", false));
}

#[test]
fn an_app_the_file_knows_already_is_not_described_twice() {
    // For a shortcut of its own, or a shipped one.
    let rio = "version = 1\n[app.my-rio]\nname = \"Rio\"\nmatch.windows = { exe = [\"rio.exe\"] }\n\n[app.my-rio.bind]\n\"cmd+j\" = \"block\"\n";
    let (text, lib) = after(rio, &library(rio).plan_terminal(&front("Rio", "Rio", "Rio")));
    let t = terminal(&lib, "my-rio");
    assert!(t.yours && text.matches("rio.exe").count() == 1, "{text}");
    // Off the list again, it keeps its shortcut.
    assert_eq!(after(&text, &t.plan_remove()).0, rio);
    // A description of the whole app is not one of its terminal.
    let kiro = rio.replace("rio.exe", "kiro.exe");
    let (_, lib) = after(&kiro, &library(&kiro).plan_terminal(&page("Kiro", XTERM)));
    assert!(terminal(&lib, "kiro-terminal").inside && !lib.terminals.iter().any(|t| t.id == "my-rio"));
    let code = page("Code", "inputarea");
    let (text, lib) = after("version = 1\n", &library("").plan_terminal(&code));
    assert!(terminal(&lib, "vscode").yours && !text.contains("Code.exe"), "{text}");
    assert_eq!(after(&text, &terminal(&lib, "vscode").plan_remove()).0, "version = 1\n");
}

#[test]
fn a_new_app_never_gets_the_id_of_another() {
    let lib = library(
        "version = 1\n[app.kiro-terminal]\nname = \"Old\"\nenabled = false\nmatch.windows = { exe = [\"old.exe\"] }\n",
    );
    assert_eq!(lib.new_id("Kiro.exe"), "kiro");
    assert_eq!(lib.new_id("Kiro-Terminal.exe"), "kiro-terminal-2", "an app that is off has its id still");
    assert_eq!(lib.new_id("finder.exe"), "finder-2", "an app of another system has one too");
    assert_eq!(lib.new_id("Terminals.exe"), "terminals-2", "and so has a group");
    let ops = lib.plan_terminal(&page("Kiro", XTERM));
    assert!(matches!(&ops[0], Op::AddApp { id, .. } if id == "kiro-terminal-2"), "{ops:?}");
}

#[test]
fn a_browser_and_a_remote_desktop_need_no_question() {
    let exes = library("").clear_exes();
    for (exe, clear) in
        [("chrome.exe", true), ("mstsc.exe", true), ("cursor.exe", false), ("putty.exe", false)]
    {
        assert_eq!(exes.iter().any(|e| e == exe), clear, "{exe}");
    }
}
