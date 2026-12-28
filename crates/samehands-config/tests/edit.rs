//! Edits to the user's `samehands.toml`: only the row concerned changes, however it is spelled.

/// A settings file with rows of every kind, as a person leaves it after a while.
const CUSTOMIZED: &str = include_str!("fixtures/customized.toml");

use samehands_config::edit::{self, EditError, Layout, NewValue, Op, Sides};
use samehands_config::model::{BindValue, FileKind, FileModel, Scope, SourceFile};
use samehands_config::parse::Parser;
use samehands_config::{Diag, builtin};
use samehands_core::context::Matcher;
use samehands_core::{Convention, Key, Os, OutChord, Trigger};

fn apply(text: &str, ops: &[Op]) -> Result<String, EditError> {
    edit::apply(text, ops, Os::Windows)
}

fn t(s: &str) -> Trigger {
    Trigger::parse(s, Convention::Mac).unwrap().0
}

fn act(id: &str) -> NewValue {
    NewValue::Action(id.into())
}

fn set(scope: Scope, chord: &str, value: NewValue) -> Op {
    Op::Set { scope, trigger: t(chord), value }
}

fn parse(text: &str) -> (FileModel, Vec<Diag>) {
    let src = SourceFile::new("samehands.toml", FileKind::User, text);
    let mut diags = Vec::new();
    let mut ord = 0;
    let m = Parser::new(0, &src, &mut diags, &mut ord).parse(text);
    (m, diags)
}

/// The value every entry for `chord` in `scope` has (one, unless the edit duplicated it).
fn values(text: &str, scope: &Scope, chord: &str) -> Vec<BindValue> {
    let (m, diags) = parse(text);
    assert!(!m.rejected && !diags.iter().any(|d| d.is_error()), "{diags:?}\n{text}");
    m.bindings
        .iter()
        .filter(|b| b.scope == *scope && b.trigger == t(chord))
        .map(|b| b.value.clone())
        .collect()
}

fn action(id: &str) -> BindValue {
    BindValue::Action { id: id.into() }
}

/// Every line of `old` that is not in `gone` is still in `new`, in the same order.
fn assert_kept(old: &str, new: &str, gone: &[&str]) {
    let mut rest = new.lines();
    for l in old.lines().filter(|l| !gone.contains(&l.trim())) {
        assert!(rest.any(|n| n == l), "lost or moved: {l:?}\n--- new file ---\n{new}");
    }
}

#[test]
fn set_adds_a_row_and_keeps_every_other_line() {
    let old = CUSTOMIZED;
    let new = apply(old, &[set(Scope::Global, "opt+space", act("launcher.open"))]).unwrap();
    assert_kept(old, &new, &[]);
    assert_eq!(new.lines().count(), old.lines().count() + 1);
    assert_eq!(values(&new, &Scope::Global, "opt+space"), [action("launcher.open")]);
}

#[test]
fn set_replaces_a_row_spelled_differently() {
    for old in [
        "version = 1\n[bind]\n\"cmd+shift+4\" = \"edit.copy\"  # mine\n",
        "version = 1\n[bind]\n\"⇧⌘4\" = { action = \"edit.copy\" }\n",
        "version = 1\n[bind.\"shift+cmd+digit4\"]\naction = \"edit.copy\"\n",
        "version = 1\nbind = { \"cmd+shift+4\" = \"edit.copy\" }\n",
    ] {
        let new = apply(old, &[set(Scope::Global, "shift+cmd+4", act("edit.paste"))]).unwrap();
        assert_eq!(values(&new, &Scope::Global, "shift+cmd+4"), [action("edit.paste")], "{new}");
        assert_eq!(new.contains("# mine"), old.contains("# mine"), "{new}");
    }
}

#[test]
fn set_on_a_detailed_row_replaces_the_result_and_keeps_the_rest() {
    let old = "version = 1\n[bind.\"cmd+e\"]\nsend = \"windows:win+e\"   # files\nonly = [\"windows\"]\nid = \"Z1\"\nenabled = false\n";
    let new = apply(old, &[set(Scope::Global, "cmd+e", act("launcher.open"))]).unwrap();
    let (m, _) = parse(&new);
    let b = &m.bindings[0];
    assert_eq!(b.value, action("launcher.open"));
    assert_eq!((b.id.as_deref(), b.enabled), (Some("Z1"), true), "{new}");
    assert_eq!(b.only.as_deref(), Some(&[Os::Windows][..]));
}

#[test]
fn every_kind_of_value_can_be_written() {
    let chord = OutChord::parse("windows:win+shift+s", Os::Windows).unwrap().0;
    let new = apply(
        "",
        &[
            set(Scope::Global, "cmd+1", NewValue::Send(chord)),
            set(Scope::Global, "cmd+2", NewValue::Block),
            set(Scope::Global, "cmd+3", NewValue::Unbind),
        ],
    )
    .unwrap();
    assert_eq!(values(&new, &Scope::Global, "cmd+1"), [BindValue::Send(chord)]);
    assert_eq!(values(&new, &Scope::Global, "cmd+2"), [BindValue::Block]);
    assert_eq!(values(&new, &Scope::Global, "cmd+3"), [BindValue::Unbind]);
}

#[test]
fn remove_deletes_only_that_row() {
    let old = CUSTOMIZED;
    let new = apply(old, &[Op::Remove { scope: Scope::Global, trigger: t("f18") }]).unwrap();
    assert_kept(old, &new, &["\"f18\" = { action = \"media.volume_up\", id = \"KY07\" }"]);
    assert_eq!(new.lines().count(), old.lines().count() - 1);
    // A row with its own table goes with the comment right above it, and nothing else.
    let new = apply(old, &[Op::Remove { scope: Scope::Global, trigger: t("opt+cmd+v") }]).unwrap();
    assert!(values(&new, &Scope::Global, "opt+cmd+v").is_empty());
    assert_eq!(values(&new, &Scope::Global, "cmd+;"), [action("input.emoji_picker")]);
    assert!(new.contains("Habits carried over") && new.contains("Not carried over on purpose"), "{new}");
}

#[test]
fn removing_a_row_keeps_notes_that_are_not_about_it() {
    let old = "version = 1\n[bind]\n\"cmd+1\" = \"tab.new\"\n\n# a note about everything\n\n# about row two\n\"cmd+2\" = \"tab.new\"\n\"cmd+3\" = \"tab.new\"\n\n# end note\n";
    for (gone, about) in [("cmd+2", false), ("cmd+3", true)] {
        let new = apply(old, &[Op::Remove { scope: Scope::Global, trigger: t(gone) }]).unwrap();
        assert!(new.contains("# a note about everything") && new.contains("# end note"), "{new}");
        assert_eq!(new.contains("# about row two"), about, "{new}");
    }
    // The last row of a table hands its notes to whatever follows.
    let old = "version = 1\n[bind]\n\"cmd+1\" = \"tab.new\"\n# keep me\n\n\"cmd+2\" = \"tab.new\"\n\n[safety]\nwindow_ms = 3000\n";
    let new = apply(old, &[Op::Remove { scope: Scope::Global, trigger: t("cmd+2") }]).unwrap();
    assert!(new.contains("# keep me"), "{new}");
    assert_eq!(parse(&new).0.safety.window_ms, Some(3000));
}

#[test]
fn set_then_remove_is_byte_identical() {
    for old in [
        CUSTOMIZED.to_string(),
        builtin::STARTER.to_string(),
        "version = 1\r\n[bind]\r\n\"cmd+1\" = \"tab.new\"\r\n\r\n[safety]\r\nwindow_ms = 3000\r\n"
            .to_string(),
        "version = 1\n[bind]\n\"cmd+1\" = \"tab.new\"\n# end\n".to_string(),
    ] {
        let mid = apply(&old, &[set(Scope::Global, "cmd+e", NewValue::Block)]).unwrap();
        assert_ne!(mid, old);
        let back = apply(&mid, &[Op::Remove { scope: Scope::Global, trigger: t("cmd+e") }]).unwrap();
        assert_eq!(back, old);
    }
}

#[test]
fn removing_the_last_row_of_an_app_removes_the_empty_table() {
    let old = "version = 1\n";
    let app = Scope::App("chrome".into());
    let mid = apply(old, &[set(app.clone(), "cmd+e", NewValue::Block)]).unwrap();
    assert_eq!(values(&mid, &app, "cmd+e"), [BindValue::Block]);
    assert!(mid.contains("[app.chrome.bind]") && !mid.contains("[app]"), "{mid}");
    let back = apply(&mid, &[Op::Remove { scope: app, trigger: t("cmd+e") }]).unwrap();
    assert_eq!(back.trim(), old.trim());
}

#[test]
fn move_keeps_only_and_id() {
    let old = CUSTOMIZED;
    let new = apply(
        old,
        &[Op::Move { scope: Scope::Global, from: t("opt+cmd+v"), into: Scope::Global, to: t("shift+cmd+v") }],
    )
    .unwrap();
    let (m, _) = parse(&new);
    let b = m.bindings.iter().find(|b| b.trigger == t("shift+cmd+v")).expect("moved");
    assert_eq!((b.id.as_deref(), b.only.is_some()), (Some("U04"), true));
    assert!(values(&new, &Scope::Global, "opt+cmd+v").is_empty());
    assert!(new.contains("Maccy is macOS-only"), "its comment moves along");
    // Onto a chord that already has a row: that row is replaced, not duplicated.
    let new =
        apply(old, &[Op::Move { scope: Scope::Global, from: t("f17"), into: Scope::Global, to: t("cmd+;") }])
            .unwrap();
    assert_eq!(values(&new, &Scope::Global, "cmd+;"), [action("media.volume_down")]);
}

#[test]
fn a_row_can_be_switched_off_and_on() {
    let old = "version = 1\n[bind]\n\"cmd+e\" = \"tab.new\"  # why\n";
    let off = apply(old, &[Op::Enable { scope: Scope::Global, trigger: t("cmd+e"), on: false }]).unwrap();
    let (m, _) = parse(&off);
    assert_eq!((m.bindings[0].enabled, &m.bindings[0].value), (false, &action("tab.new")));
    assert!(off.contains("# why"), "{off}");
    let on = apply(&off, &[Op::Enable { scope: Scope::Global, trigger: t("cmd+e"), on: true }]).unwrap();
    assert!(parse(&on).0.bindings[0].enabled);
}

#[test]
fn windows_key_replaces_the_value_and_keeps_its_comment() {
    let old = CUSTOMIZED;
    let keys = |text: &str| parse(text).0.keyboards[0].windows_key.clone().unwrap().0;
    let new = apply(old, &[Op::WindowsKey(vec![Key::CapsLock])]).unwrap();
    assert_eq!(keys(&new), [Key::CapsLock]);
    assert!(new.contains("# Right Cmd = the real Windows key"), "{new}");
    let two = apply(&new, &[Op::WindowsKey(vec![Key::MetaRight, Key::CapsLock])]).unwrap();
    assert_eq!(keys(&two), [Key::MetaRight, Key::CapsLock]);
    assert!(keys(&apply(&two, &[Op::WindowsKey(vec![])]).unwrap()).is_empty());
    assert_eq!(keys(&apply("", &[Op::WindowsKey(vec![Key::AltRight])]).unwrap()), [Key::AltRight]);
}

#[test]
fn one_side_only_and_back_leaves_the_file_as_it_was() {
    for old in [CUSTOMIZED.into(), builtin::STARTER.into(), "version = 1\n".to_string()] {
        let left = apply(&old, &[Op::Sides(Sides::LeftOnly)]).unwrap();
        let (m, diags) = parse(&left);
        assert!(diags.is_empty(), "{diags:?}\n{left}");
        let none: Vec<Key> = m.keyboards.iter().flat_map(|k| &k.roles_mac).map(|r| r.0).collect();
        assert_eq!(none, [Key::MetaRight, Key::AltRight, Key::ControlRight], "{left}");
        assert!(m.keyboards.iter().flat_map(|k| &k.roles_mac).all(|r| r.1.is_none()));
        assert_eq!(apply(&left, &[Op::Sides(Sides::LeftOnly)]).unwrap(), left);
        assert_eq!(apply(&left, &[Op::Sides(Sides::Both)]).unwrap(), old);
    }
}

#[test]
fn another_layout_and_back_leaves_the_file_as_it_was() {
    let pc = "version = 1\n[profile]\nkeyboard = \"pc\"\n";
    let used =
        format!("{pc}[keyboard.pc]\nwindows_key = \"CapsLock\" # mine\n[bind]\n\"cmd+e\" = \"block\"\n");
    let to_pc = Op::Keyboard("pc".into());
    let files = [
        apply(CUSTOMIZED, std::slice::from_ref(&to_pc)).unwrap(),
        apply(builtin::STARTER, &[to_pc]).unwrap(),
        apply(CUSTOMIZED, &[Op::Shortcuts(Convention::Win)]).unwrap(),
        pc.to_string(),
        used,
    ];
    for old in files {
        let new = apply(&old, &[Op::Layout(Layout::AsPrinted)]).unwrap();
        let (_, diags) = parse(&new);
        assert!(diags.is_empty(), "{diags:?}\n{new}");
        assert_ne!(new, old);
        assert_eq!(apply(&new, &[Op::Layout(Layout::AsPrinted)]).unwrap(), new);
        assert_eq!(apply(&new, &[Op::Layout(Layout::Copied)]).unwrap(), old);
    }
}

#[test]
fn a_layout_keeps_the_users_other_roles() {
    let own =
        "version = 1\n[profile]\nkeyboard = \"pc\"\n[keyboard.pc.roles.mac]\nCapsLock = \"lctrl\" # mine\n";
    let mixed = format!("{own}MetaLeft = \"none\"\nAltLeft = \"ropt\" # why\n");
    assert_eq!(apply(&mixed, &[Op::Layout(Layout::Copied)]).unwrap(), own);
    let printed = format!("{own}MetaLeft = \"lcmd\"\nAltLeft = \"lopt\" # why\n");
    assert_eq!(apply(&mixed, &[Op::Layout(Layout::AsPrinted)]).unwrap(), printed);
}

#[test]
fn the_keyboard_and_the_shortcuts_are_a_word_each() {
    let was = |text: &str, line: &str| text.lines().any(|l| l == line);
    let to_win = [Op::Shortcuts(Convention::Win), Op::Keyboard("pc".into())];
    let to_mac = [Op::Shortcuts(Convention::Mac), Op::Keyboard("apple".into())];
    for old in [CUSTOMIZED, builtin::STARTER] {
        let new = apply(old, &to_win).unwrap();
        assert_kept(old, &new, &["shortcuts  = \"mac\"", "keyboard   = \"apple\""]);
        assert!(was(&new, "shortcuts  = \"windows\"") && was(&new, "keyboard   = \"pc\""), "{new}");
        assert_eq!(new.lines().count(), old.lines().count());
        // The rows are still written the Mac way.
        assert_eq!(parse(&new).0.convention, Convention::Mac);
        assert_eq!(apply(&new, &to_mac).unwrap(), old);
    }
    let new = apply("version = 1\n", &to_win).unwrap();
    let (m, diags) = parse(&new);
    assert!(diags.is_empty(), "{diags:?}\n{new}");
    assert_eq!((m.profile.shortcuts, m.profile.keyboard.as_deref()), (Some(Convention::Win), Some("pc")));
}

#[test]
fn both_sides_keeps_the_users_own_roles() {
    let old = "version = 1\n[keyboard.apple.roles.mac]\nCapsLock = \"lctrl\" # mine\nAltRight = \"none\"\n";
    let new = apply(old, &[Op::Sides(Sides::Both)]).unwrap();
    assert_eq!(new, "version = 1\n[keyboard.apple.roles.mac]\nCapsLock = \"lctrl\" # mine\n");
}

#[test]
fn add_app_writes_a_matcher_the_parser_accepts() {
    let add = Op::AddApp {
        id: "obsidian".into(),
        name: "Obsidian".into(),
        is: Matcher { exe: vec!["Obsidian.exe".into()], ..Matcher::default() },
    };
    let app = Scope::App("obsidian".into());
    let new = apply("version = 1\n", &[add.clone(), set(app.clone(), "cmd+e", NewValue::Block)]).unwrap();
    let (m, diags) = parse(&new);
    assert!(diags.is_empty(), "{diags:?}\n{new}");
    assert_eq!(m.apps[0].name.as_deref(), Some("Obsidian"));
    assert_eq!(m.apps[0].matchers.get(Os::Windows).map(Vec::len), Some(1));
    assert_eq!(values(&new, &app, "cmd+e"), [BindValue::Block]);
    // Twice is once.
    assert_eq!(apply(&new, &[add]).unwrap(), new);
}

/// One control of an app.
fn part(exe: &str, control: &str) -> Matcher {
    Matcher { exe: vec![exe.into()], focus_class: vec![control.into()], ..Matcher::default() }
}

/// An app's entry: whether it is on, its groups, its first matcher.
fn app(text: &str, id: &str) -> Option<(Option<bool>, Vec<String>, Matcher)> {
    let (m, diags) = parse(text);
    assert!(diags.is_empty(), "{diags:?}\n{text}");
    let a = m.apps.into_iter().find(|a| a.id == id)?;
    Some((
        a.enabled,
        a.groups,
        a.matchers.get(Os::Windows).and_then(|m| m.first().cloned()).unwrap_or_default(),
    ))
}

fn groups(app: &str, join: &[&str], leave: &[&str]) -> Op {
    let own = |list: &[&str]| list.iter().map(|g| g.to_string()).collect();
    Op::Groups { app: app.into(), join: own(join), leave: own(leave) }
}

#[test]
fn an_app_can_be_added_by_one_of_its_controls() {
    let add = Op::AddApp {
        id: "kiro-terminal".into(),
        name: "Kiro: terminal".into(),
        is: part("Kiro.exe", "xterm-helper-textarea"),
    };
    let new = apply("version = 1\n", &[add]).unwrap();
    let (_, _, m) = app(&new, "kiro-terminal").unwrap();
    assert_eq!((m.exe, m.focus_class), (vec!["kiro.exe".into()], vec!["xterm-helper-textarea".into()]));
}

#[test]
fn an_app_joins_groups_once_and_leaves_them_again() {
    let old = "version = 1\n\n# my terminal\n[app.rio]\nname = \"Rio\"\nmatch.windows = { exe = [\"rio.exe\"] }\n\n[app.rio.bind]\n\"cmd+j\" = \"block\"\n";
    let new = apply(old, &[groups("rio", &["terminals", "literal-control"], &[])]).unwrap();
    assert_kept(old, &new, &[]);
    assert_eq!(app(&new, "rio").unwrap().1, ["terminals", "literal-control"]);
    assert_eq!(apply(&new, &[groups("rio", &["terminals"], &[])]).unwrap(), new, "twice is once");
    // Another group in place of one.
    let other = apply(&new, &[groups("rio", &["browsers"], &["terminals"])]).unwrap();
    assert_eq!(app(&other, "rio").unwrap().1, ["literal-control", "browsers"]);
    // The entry has rows of its own, so it stays.
    assert_eq!(apply(&new, &[groups("rio", &[], &["terminals", "literal-control", "games"])]).unwrap(), old);
    assert_eq!(apply(old, &[groups("nobody", &[], &["terminals"])]).unwrap(), old);
}

#[test]
fn an_entry_that_was_only_there_for_its_groups_goes_with_them() {
    for old in [builtin::STARTER, CUSTOMIZED, "version = 1\n"] {
        let add = Op::AddApp {
            id: "kiro-terminal".into(),
            name: "Kiro: terminal".into(),
            is: part("Kiro.exe", "xterm-helper-textarea"),
        };
        let new = apply(old, &[add, groups("kiro-terminal", &["terminals"], &[])]).unwrap();
        assert_kept(old, &new, &[]);
        assert_eq!(apply(&new, &[groups("kiro-terminal", &[], &["terminals"])]).unwrap(), old);
    }
}

#[test]
fn an_app_is_switched_off_and_on_without_a_trace() {
    let rows = "version = 1\n[app.windows-terminal.bind]\n\"cmd+j\" = \"block\" # mine\n\n[safety]\nwindow_ms = 3000\n";
    let noted = "version = 1\n\n# my shell\n[app.windows-terminal]\nname = \"Shell\"\n";
    for old in [builtin::STARTER, CUSTOMIZED, "version = 1\n", rows, noted] {
        let turn =
            |text: &str, on| apply(text, &[Op::EnableApp { id: "windows-terminal".into(), on }]).unwrap();
        let off = turn(old, false);
        assert_eq!(app(&off, "windows-terminal").unwrap().0, Some(false), "{off}");
        assert_kept(old, &off, &[]);
        assert_eq!((turn(&off, false), turn(&off, true)), (off.clone(), old.to_string()));
        assert_eq!(turn(old, true), old);
    }
}

#[test]
fn broken_toml_is_refused_with_its_line() {
    let e = apply("version = 1\n[bind]\n\"cmd+e\" = \n", &[Op::WindowsKey(vec![])]).unwrap_err();
    assert_eq!(e.line, 3, "{e:?}");
    // Not a table where one is needed: refused, never replaced.
    let e = apply("version = 1\nbind = 3\n", &[set(Scope::Global, "cmd+e", NewValue::Block)]).unwrap_err();
    assert_eq!(e.line, 2, "{e:?}");
}

#[test]
fn an_empty_file_gets_its_version() {
    let new = apply("", &[set(Scope::Global, "cmd+e", NewValue::Block)]).unwrap();
    assert!(new.starts_with("version = 1\n"), "{new}");
    assert_eq!(values(&new, &Scope::Global, "cmd+e"), [BindValue::Block]);
}

#[test]
fn a_file_with_only_detailed_rows_accepts_a_simple_one() {
    let old = "version = 1\n\n[bind.\"cmd+e\"]\naction = \"tab.new\"\n\n[bind.\"cmd+e\".on.windows]\naction = \"tab.next\"\n";
    let new = apply(old, &[set(Scope::Global, "cmd+j", NewValue::Block)]).unwrap();
    assert_eq!(values(&new, &Scope::Global, "cmd+j"), [BindValue::Block], "{new}");
    assert_eq!(values(&new, &Scope::Global, "cmd+e"), [action("tab.new")], "{new}");
    // Changing the action of a row with a Windows override changes what Windows does.
    let new = apply(old, &[set(Scope::Global, "cmd+e", act("tab.prev"))]).unwrap();
    let (m, _) = parse(&new);
    assert!(m.bindings[0].on.get(Os::Windows).is_none_or(|o| o.value.is_none()), "{new}");
}

#[test]
fn a_row_for_another_system_is_never_overwritten() {
    let old = "version = 1\n[bind]\n\"cmd+e\" = { action = \"tab.new\", only = [\"macos\"] }\n\"cmd+j\" = \"tab.next\"\n";
    let e = apply(old, &[set(Scope::Global, "cmd+e", NewValue::Block)]).unwrap_err();
    assert_eq!(e.line, 3);
    assert!(
        apply(
            old,
            &[Op::Move { scope: Scope::Global, from: t("cmd+j"), into: Scope::Global, to: t("cmd+e") }]
        )
        .is_err()
    );
    let both = old.replace("[\"macos\"]", "[\"macos\", \"windows\"]");
    assert!(apply(&both, &[set(Scope::Global, "cmd+e", NewValue::Block)]).is_ok());
}

#[test]
fn notes_on_a_detailed_row_survive_a_new_value() {
    let old =
        "version = 1\n[bind.\"cmd+j\"]\n# why I need it\naction = \"edit.copy\"  # every day\nid = \"Z1\"\n";
    let new = apply(old, &[set(Scope::Global, "cmd+j", act("edit.cut"))]).unwrap();
    assert_eq!(new, old.replace("edit.copy", "edit.cut"));
    let send = NewValue::Send(OutChord::parse("windows:win+v", Os::Windows).unwrap().0);
    let new = apply(old, &[set(Scope::Global, "cmd+j", send.clone())]).unwrap();
    assert!(new.contains("# why I need it\nsend = \"windows:win+v\"  # every day\n"), "{new}");
    assert_eq!(values(&new, &Scope::Global, "cmd+j").len(), 1);
    // Rows with a table of their own.
    let old = CUSTOMIZED;
    for value in [act("window.minimize"), send] {
        let new = apply(old, &[set(Scope::Global, "opt+cmd+left", value)]).unwrap();
        let notes = |s: &str| s.matches('#').count();
        assert_eq!(notes(&new), notes(old), "{new}");
    }
}

#[test]
fn switching_a_row_on_takes_its_id_off_the_list_of_disabled_rows() {
    let old = "version = 1\n[bind]\n\"cmd+j\" = { action = \"edit.copy\", id = \"Z1\" }\n[rows]\ndisable = [\"E11\", \"Z1\"] # mine\n";
    let on = Op::Enable { scope: Scope::Global, trigger: t("cmd+j"), on: true };
    for op in [on, set(Scope::Global, "cmd+j", act("edit.copy"))] {
        assert_eq!(apply(old, &[op]).unwrap(), old.replace(", \"Z1\"]", "]"));
    }
}
