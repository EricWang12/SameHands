//! The list the settings app shows, the edits it plans and the clashes it reports.

use samehands_config::edit::{self, EditError, Op, Sides};
use samehands_config::explain::{ContextSel, find_context};
use samehands_config::labels::{os_chord, passes_as, user_chord};
use samehands_config::model::Scope;
use samehands_config::shortcuts::{
    self, Change, Clash, Library, Row, RowOrigin, RowState, What, check, plan,
};
use samehands_config::{AdvisoryFacts, FileKind, HostFacts, SourceFile, compile, with_builtins};
use samehands_core::binding::Binding;
use samehands_core::{Convention, Key, Os, OutChord, Role, Trigger};

fn apply(text: &str, ops: &[Op]) -> Result<String, EditError> {
    edit::apply(text, ops, Os::Windows)
}

fn library(text: &str) -> Library {
    shortcuts::library(text, Os::Windows)
}

fn t(s: &str) -> Trigger {
    Trigger::parse(s, Convention::Mac).unwrap().0
}

/// A settings file with rows of every kind, as a person leaves it after a while.
fn customized() -> String {
    include_str!("fixtures/customized.toml").into()
}

fn chrome() -> Scope {
    Scope::App("chrome".into())
}

fn row<'a>(lib: &'a Library, scope: &Scope, chord: &str) -> &'a Row {
    let hits: Vec<&Row> = lib.rows.iter().filter(|r| r.scope == *scope && r.trigger == t(chord)).collect();
    assert_eq!(hits.len(), 1, "{chord}: {:?}", hits.iter().map(|r| &r.title).collect::<Vec<_>>());
    hits[0]
}

fn titled<'a>(lib: &'a Library, title: &str) -> &'a Row {
    let hits: Vec<&Row> = lib.rows.iter().filter(|r| r.scope == Scope::Global && r.title == title).collect();
    assert_eq!(hits.len(), 1, "{title}: {}", hits.len());
    hits[0]
}

fn save(to: &str, r: &Row) -> Change {
    Change::Save { to: t(to), place: r.scope.clone(), what: r.what.clone() }
}

/// Apply a change to the row a person would pick, and return the new text.
fn go(text: &str, pick: impl Fn(&Library) -> &Row, change: impl Fn(&Row) -> Change) -> String {
    let lib = library(text);
    let r = pick(&lib);
    let ops = plan(&lib, r, &change(r));
    let new = apply(text, &ops).unwrap_or_else(|e| panic!("{e}\n{ops:?}"));
    let errors: Vec<_> = library(&new).problems.into_iter().filter(|d| d.is_error()).collect();
    assert!(errors.is_empty(), "{errors:?}\n{new}");
    new
}

/// What the engine itself does with `chord` once the text is live.
fn engine_does(text: &str, app: Option<&str>, chord: &str) -> String {
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, text)]);
    let map =
        compile(&files, &HostFacts::default(), &AdvisoryFacts::default(), 1, false).keyboard.desired_map;
    let facts = HostFacts { active_map: Some(map), ..HostFacts::default() };
    let out = compile(&files, &facts, &AdvisoryFacts::default(), 1, true);
    let ctx = app.map(|a| find_context(&out, &ContextSel::App(a.into())).unwrap()).unwrap_or(0);
    let km = &out.config.keymap;
    let rec = out.explain.iter().find(|r| r.context == ctx && r.trigger == t(chord));
    let binding = match rec.and_then(|r| r.binding).map(|b| km.binding(b)) {
        Some(b) if !b.is_empty() => b,
        _ => km.binding(km.context(ctx).fallback[t(chord).roles.index()]),
    };
    match binding {
        Binding::Native | Binding::Materialize { .. } => {
            os_chord(&passes_as(&t(chord), Os::Windows).unwrap())
        }
        Binding::Keys { strokes, .. } => strokes
            .iter()
            .map(|s| os_chord(&OutChord { os: Os::Windows, mods: s.mods, key: s.key }))
            .collect::<Vec<_>>()
            .join(", then "),
        Binding::Remap { key } => {
            os_chord(&OutChord { os: Os::Windows, mods: samehands_core::OutMods::NONE, key: *key })
        }
        Binding::Swallow => "Nothing".into(),
        other => format!("{other:?}"),
    }
}

#[test]
fn region_screenshot_reads_in_plain_words() {
    let lib = library(&customized());
    let r = row(&lib, &Scope::Global, "shift+cmd+4");
    assert_eq!(r.title, "Screenshot of an area");
    assert_eq!((r.group, r.result.as_str()), ("Screenshots", "Win+Shift+S"));
    assert_eq!((&r.origin, r.state, r.protected), (&RowOrigin::Default, RowState::On, false));
    assert_eq!(user_chord(&r.trigger), "⇧⌘4");
}

#[test]
fn results_agree_with_the_engine() {
    let text = customized();
    let lib = library(&text);
    let mut checked = 0;
    for r in lib.rows.iter().filter(|r| r.state == RowState::On) {
        let member = lib.places.iter().find(|p| p.groups.contains(&r.scope)).map(|p| &p.scope);
        let app = match (&r.scope, member) {
            (Scope::App(a), _) | (Scope::Group(_), Some(Scope::App(a))) => Some(a.as_str()),
            (Scope::Global, _) => None,
            _ => continue,
        };
        let engine = engine_does(&text, app, &r.trigger.canonical());
        // Window actions and held sessions have words of their own.
        if engine.contains('{') {
            assert!(!r.result.is_empty());
            continue;
        }
        assert_eq!(r.result, engine, "{} {}", user_chord(&r.trigger), r.title);
        checked += 1;
    }
    assert!(checked > 90, "{checked}");
}

#[test]
fn every_row_has_a_title_a_group_and_a_result() {
    let lib = library(&customized());
    assert!(lib.rows.len() > 130, "{}", lib.rows.len());
    for r in &lib.rows {
        assert!(!r.title.is_empty() && !r.title.contains("::") && !r.title.contains('.'), "{r:?}");
        assert!(!r.result.is_empty() && r.group != "Other", "{r:?}");
    }
    for a in &lib.actions {
        assert!(!a.title.is_empty() && !a.result.is_empty(), "{a:?}");
    }
}

#[test]
fn macos_only_apps_are_not_listed() {
    let lib = library(&customized());
    let names: Vec<&str> = lib.places.iter().map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"Google Chrome") && names.contains(&"File Explorer"), "{names:?}");
    assert!(names.contains(&"Browsers"), "{names:?}");
    for gone in ["Safari", "Finder", "iTerm2", "Moonlight", "Games"] {
        assert!(!names.contains(&gone), "{gone}");
    }
}

#[test]
fn rebind_moves_the_row_and_stops_the_old_keys() {
    let new = go(&customized(), |l| row(l, &Scope::Global, "cmd+t"), |r| save("opt+t", r));
    let lib = library(&new);
    let r = titled(&lib, "New tab");
    assert_eq!(r.trigger, t("opt+t"));
    assert_eq!(r.origin, RowOrigin::Changed { was: Some(t("cmd+t")), instead_of: None });
    assert_eq!(engine_does(&new, None, "opt+t"), "Ctrl+T");
    assert_eq!(engine_does(&new, None, "cmd+t"), "Nothing");
    assert_eq!(engine_does(&new, Some("chrome"), "opt+t"), "Ctrl+T");
}

#[test]
fn reset_and_moving_back_both_restore_the_file() {
    let old = customized();
    let new = go(&old, |l| row(l, &Scope::Global, "cmd+t"), |r| save("opt+t", r));
    assert_eq!(go(&new, |l| titled(l, "New tab"), |_| Change::Reset), old);
    assert_eq!(go(&new, |l| titled(l, "New tab"), |r| save("cmd+t", r)), old);
    // Moved twice: only the last keys count, and the way back is the same.
    let twice = go(&new, |l| titled(l, "New tab"), |r| save("opt+y", r));
    assert_eq!(engine_does(&twice, None, "opt+t"), "Alt+T");
    assert_eq!(engine_does(&twice, None, "cmd+t"), "Nothing");
    assert_eq!(go(&twice, |l| titled(l, "New tab"), |_| Change::Reset), old);
}

#[test]
fn swap_two_shortcuts_then_reset_one() {
    let old = customized();
    // Find takes ⌘G from Find next: Find next is listed as off, with the reason.
    let one = go(&old, |l| titled(l, "Find"), |r| save("cmd+g", r));
    let lib = library(&one);
    let lost = titled(&lib, "Find next match");
    assert_eq!(lost.state, RowState::Off);
    assert!(lost.note.as_deref().is_some_and(|n| n.contains("Find")), "{lost:?}");
    // Then Find next gets ⌘F.
    let two = go(&one, |l| titled(l, "Find next match"), |r| save("cmd+f", r));
    assert_eq!(engine_does(&two, None, "cmd+g"), "Ctrl+F");
    assert_eq!(engine_does(&two, None, "cmd+f"), "F3");
    let lib = library(&two);
    assert_eq!(titled(&lib, "Find").trigger, t("cmd+g"));
    assert_eq!(titled(&lib, "Find next match").trigger, t("cmd+f"));
    // Neither can go home alone, so resetting one resets both.
    assert_eq!(go(&two, |l| titled(l, "Find"), |_| Change::Reset), old);
}

#[test]
fn a_ring_of_three_resets_together() {
    let old = customized();
    let a = go(&old, |l| titled(l, "Bold"), |r| save("cmd+i", r));
    let b = go(&a, |l| titled(l, "Italic"), |r| save("cmd+u", r));
    let c = go(&b, |l| titled(l, "Underline"), |r| save("cmd+b", r));
    assert_eq!(engine_does(&c, None, "cmd+b"), "Ctrl+U");
    assert_eq!(go(&c, |l| titled(l, "Italic"), |_| Change::Reset), old);
}

#[test]
fn turn_off_then_on_restores_the_file() {
    let old = customized();
    let off = go(&old, |l| titled(l, "Hide the app"), |_| Change::TurnOff);
    let lib = library(&off);
    assert_eq!(titled(&lib, "Hide the app").state, RowState::Off);
    assert_eq!(engine_does(&off, None, "cmd+h"), "Nothing");
    assert_eq!(go(&off, |l| titled(l, "Hide the app"), |_| Change::TurnOn), old);
    // Off, then given new keys: it works there and the old keys still do nothing.
    let moved = go(&off, |l| titled(l, "Hide the app"), |r| save("opt+h", r));
    assert_eq!(titled(&library(&moved), "Hide the app").state, RowState::On);
    assert_eq!(engine_does(&moved, None, "cmd+h"), "Nothing");
}

/// A row that keeps a Windows shortcut from firing: off means Windows has it back.
#[test]
fn turning_off_a_switched_off_shortcut_gives_it_back_to_windows() {
    let old = customized();
    fn permanent_delete(l: &Library) -> &Row {
        row(l, &Scope::Group("file-managers".into()), "cmd+forwarddelete")
    }
    let explorer = Some("explorer");
    assert_eq!(engine_does(&old, explorer, "cmd+forwarddelete"), "Nothing");
    let off = go(&old, permanent_delete, |_| Change::TurnOff);
    assert_eq!(permanent_delete(&library(&off)).state, RowState::Off);
    assert_eq!(engine_does(&off, explorer, "cmd+forwarddelete"), "Ctrl+Delete");
    assert_eq!(go(&off, permanent_delete, |_| Change::TurnOn), old);
    let moved = go(&old, permanent_delete, |r| save("cmd+f4", r));
    assert_eq!(engine_does(&moved, explorer, "cmd+forwarddelete"), "Ctrl+Delete");
    assert_eq!(engine_does(&moved, explorer, "cmd+f4"), "Nothing");
}

#[test]
fn your_own_rows_can_be_moved_turned_off_and_deleted() {
    let old = customized();
    let lib = library(&old);
    assert_eq!(row(&lib, &Scope::Global, "opt+cmd+left").origin, RowOrigin::Yours);
    let moved = go(&old, |l| row(l, &Scope::Global, "opt+cmd+left"), |r| save("ctrl+opt+left", r));
    assert!(moved.contains("U05a") && moved.contains("Win+Left in ALL apps"), "{moved}");
    assert_eq!(engine_does(&moved, None, "ctrl+opt+left"), "Win+Left");
    let off = go(&old, |l| row(l, &Scope::Global, "opt+cmd+left"), |_| Change::TurnOff);
    assert_eq!(row(&library(&off), &Scope::Global, "opt+cmd+left").state, RowState::Off);
    assert_eq!(engine_does(&off, None, "opt+cmd+left"), "Ctrl+Alt+Left");
    let on = go(&off, |l| row(l, &Scope::Global, "opt+cmd+left"), |_| Change::TurnOn);
    assert_eq!(engine_does(&on, None, "opt+cmd+left"), "Win+Left");
    let gone = go(&old, |l| row(l, &Scope::Global, "opt+cmd+left"), |_| Change::Delete);
    assert!(!library(&gone).rows.iter().any(|r| r.trigger == t("opt+cmd+left") && r.scope == Scope::Global));
}

#[test]
fn an_off_by_default_row_can_be_turned_on() {
    let old = customized();
    let lib = library(&old);
    assert_eq!(row(&lib, &Scope::Global, "f16").state, RowState::OffByDefault);
    let on = go(&old, |l| row(l, &Scope::Global, "f16"), |_| Change::TurnOn);
    assert_eq!(row(&library(&on), &Scope::Global, "f16").state, RowState::On);
    assert_eq!(engine_does(&on, None, "f16"), "Mute");
    assert_eq!(go(&on, |l| row(l, &Scope::Global, "f16"), |_| Change::TurnOff), old);
}

#[test]
fn rows_switched_off_by_id_or_tag_read_as_off() {
    let text = "version = 1\n[profile]\ndisable_tags = [\"emacs\"]\n[rows]\ndisable = [\"A16\"]\nenable = [\"KY05\"]\n";
    let lib = library(text);
    assert_eq!(row(&lib, &Scope::Global, "cmd+t").state, RowState::Off);
    assert_eq!(row(&lib, &Scope::Global, "ctrl+a").state, RowState::Off);
    assert_eq!(row(&lib, &Scope::Global, "f16").state, RowState::On);
    let on = go(text, |l| row(l, &Scope::Global, "cmd+t"), |_| Change::TurnOn);
    assert_eq!(row(&library(&on), &Scope::Global, "cmd+t").state, RowState::On);
    // Also when the user's file switches the keys off a second time.
    let twice = format!("{text}[bind]\n\"ctrl+a\" = \"block\"\n");
    let on = go(&twice, |l| row(l, &Scope::Global, "ctrl+a"), |_| Change::TurnOn);
    assert_eq!(engine_does(&on, None, "ctrl+a"), "Home");
}

#[test]
fn one_app_only_leaves_the_global_row_alone() {
    let new = go(
        &customized(),
        |l| row(l, &Scope::Global, "cmd+t"),
        |r| Change::Save { to: t("opt+t"), place: chrome(), what: r.what.clone() },
    );
    let lib = library(&new);
    assert_eq!(row(&lib, &Scope::Global, "cmd+t").origin, RowOrigin::Default);
    assert_eq!(row(&lib, &chrome(), "opt+t").title, "New tab");
    assert_eq!(engine_does(&new, Some("chrome"), "opt+t"), "Ctrl+T");
    assert_eq!(engine_does(&new, Some("chrome"), "cmd+t"), "Nothing");
    assert_eq!(engine_does(&new, Some("edge"), "cmd+t"), "Ctrl+T");
}

#[test]
fn what_a_shortcut_does_can_be_changed() {
    let old = customized();
    let send = What::Send(OutChord::parse("win+printscreen", Os::Windows).unwrap().0);
    let change = |r: &Row| Change::Save { to: r.trigger, place: r.scope.clone(), what: send.clone() };
    let new = go(&old, |l| row(l, &Scope::Global, "shift+cmd+4"), change);
    let lib = library(&new);
    let r = titled(&lib, "Press Win+PrtScn");
    assert_eq!((r.trigger, r.result.as_str()), (t("shift+cmd+4"), "Win+PrtScn"));
    assert!(titled(&lib, "Screenshot of an area").displaced(), "listed, so that it can get new keys");
    assert_eq!(r.origin, RowOrigin::Changed { was: None, instead_of: Some("Screenshot of an area".into()) });
    assert_eq!(engine_does(&new, None, "shift+cmd+4"), "Win+PrtScn");
    assert_eq!(go(&new, |l| titled(l, "Press Win+PrtScn"), |_| Change::Reset), old);
    assert_eq!(go(&new, |l| titled(l, "Screenshot of an area"), |_| Change::TurnOn), old);
}

#[test]
fn a_new_shortcut_can_be_added() {
    let old = customized();
    let lib = library(&old);
    let what = What::Send(OutChord::parse("win+e", Os::Windows).unwrap().0);
    let new = apply(&old, &lib.plan_add(&Scope::Global, t("cmd+e"), &what)).unwrap();
    let lib = library(&new);
    let r = row(&lib, &Scope::Global, "cmd+e");
    assert_eq!((&r.origin, r.result.as_str()), (&RowOrigin::Yours, "Win+E"));
}

fn clashes(text: &str, scope: Scope, chord: &str) -> Vec<Clash> {
    let lib = library(text);
    let what = What::Action("launcher.open".into());
    let ops = lib.plan_add(&scope, t(chord), &what);
    check(&lib, &apply(text, &ops).unwrap(), &scope, &t(chord), None)
}

fn refused(c: &[Clash]) -> bool {
    c.iter().any(|c| matches!(c, Clash::Refuse(_)))
}

#[test]
fn keys_needed_for_typing_are_refused() {
    for k in ["k", "shift+k", "space", "enter", "left", "shift+4", "numpad1"] {
        assert!(refused(&clashes(&customized(), Scope::Global, k)), "{k}");
    }
    for k in ["f16", "cmd+k", "opt+enter", "ctrl+left", "home"] {
        assert!(!refused(&clashes(&customized(), Scope::Global, k)), "{k}");
    }
}

#[test]
fn chords_windows_keeps_are_refused_in_plain_words() {
    for k in ["win+l", "ctrl+opt+forwarddelete"] {
        let c = clashes(&customized(), Scope::Global, k);
        assert!(refused(&c), "{k}: {c:?}");
        assert!(c.iter().all(|c| !c.text().contains("SH") && !c.text().contains('`')), "{c:?}");
    }
    // With no Windows key there is nothing to press.
    let none = customized().replace("windows_key = \"MetaRight\"", "windows_key = \"none\"");
    assert!(refused(&clashes(&none, Scope::Global, "win+e")));
}

#[test]
fn taking_a_used_chord_names_what_it_replaces() {
    let c = clashes(&customized(), Scope::Global, "cmd+t");
    assert!(!refused(&c));
    assert!(c.iter().any(|c| c.text().contains("New tab")), "{c:?}");
    assert!(clashes(&customized(), Scope::Global, "opt+cmd+k").is_empty());
}

#[test]
fn global_change_names_replaced_and_protected_places() {
    let c = clashes(&customized(), Scope::Global, "cmd+[");
    let all = c.iter().map(|c| c.text()).collect::<Vec<_>>().join("\n");
    assert!(all.contains("Browsers") && all.contains("Go back"), "{all}");
    let c = clashes(&customized(), Scope::Global, "ctrl+c");
    let all = c.iter().map(|c| c.text()).collect::<Vec<_>>().join("\n");
    assert!(all.contains("Terminals") && all.contains("keep"), "{all}");
}

#[test]
fn an_unchanged_row_has_no_clash_with_itself() {
    let text = customized();
    let lib = library(&text);
    let r = row(&lib, &Scope::Global, "cmd+t");
    assert!(check(&lib, &text, &r.scope, &r.trigger, Some(r)).is_empty());
}

/// A person's "tile left everywhere" beats the browsers' own "previous tab".
#[test]
fn a_rule_of_the_users_for_everywhere_overrules_shipped_rows_for_some_apps() {
    let text = customized();
    let lib = library(&text);
    let tab = |lib: &Library| row(lib, &Scope::Group("browsers".into()), "opt+cmd+left").clone();
    assert_eq!(tab(&lib).state, RowState::Off);
    assert_eq!(tab(&lib).note.as_deref(), Some("⌥⌘← is “Tile the window on the left half” everywhere"));
    // Switching it on makes it win in browsers, and only there.
    let on = go(&text, |l| row(l, &Scope::Group("browsers".into()), "opt+cmd+left"), |_| Change::TurnOn);
    assert_eq!(tab(&library(&on)).state, RowState::On);
    assert_eq!(engine_does(&on, Some("chrome"), "opt+cmd+left"), "Ctrl+Shift+Tab");
    assert_eq!(engine_does(&on, None, "opt+cmd+left"), "Win+Left");
    // Reset goes back to the rule for everywhere.
    let back = go(&on, |l| row(l, &Scope::Group("browsers".into()), "opt+cmd+left"), |_| Change::Reset);
    assert_eq!(tab(&library(&back)).state, RowState::Off);
}

/// Keys switched off everywhere are off in browsers too, where they have a row of their own.
#[test]
fn keys_switched_off_everywhere_are_off_in_every_app() {
    let text = "version = 1\n[bind]\n\"opt+cmd+i\" = \"block\"\n";
    let lib = library(text);
    let r = row(&lib, &Scope::Group("browsers".into()), "opt+cmd+i");
    assert_eq!((r.state, r.note.as_deref()), (RowState::Off, Some("⌥⌘I does nothing everywhere")));
    assert_eq!(engine_does(text, Some("chrome"), "opt+cmd+i"), "Nothing");
    let text = text.replace("block", "unbind");
    let r = row(&library(&text), &Scope::Group("browsers".into()), "opt+cmd+i").clone();
    assert_eq!((r.state, r.note.as_deref()), (RowState::Off, Some("⌥⌘I is left to the app everywhere")));
    assert_eq!(engine_does(&text, Some("chrome"), "opt+cmd+i"), "Ctrl+Alt+I");
}

#[test]
fn search_understands_words_and_chords() {
    let lib = library(&customized());
    let find = |q: &str| -> Vec<String> {
        lib.rows.iter().filter(|r| r.matches(q)).map(|r| user_chord(&r.trigger)).collect()
    };
    assert!(find("screenshot area").contains(&"⇧⌘4".to_string()));
    for q in ["⇧⌘4", "cmd+shift+4", "Command Shift 4", "command shift 4"] {
        assert_eq!(find(q), ["⇧⌘4"], "{q}");
    }
    assert!(find("win+shift+s").contains(&"⇧⌘4".to_string()));
    assert!(find("").len() == lib.rows.len() && find("zzzz").is_empty());
}

#[test]
fn a_broken_file_still_lists_the_defaults_and_says_where_it_broke() {
    let lib = library("version = 1\n[bind\n");
    assert!(lib.rows.len() > 100);
    assert!(lib.problems.iter().any(|d| d.is_error() && d.line == 2), "{:?}", lib.problems);
}

#[test]
fn the_windows_key_is_reported() {
    assert_eq!(library(&customized()).windows_keys, [Key::MetaRight]);
    assert_eq!(library("").windows_keys, [Key::MetaRight]);
    let two = customized().replace("\"MetaRight\"  ", "[\"MetaRight\", \"CapsLock\"]  ");
    assert_eq!(library(&two).windows_keys, [Key::MetaRight, Key::CapsLock]);
    assert!(library("version = 1\n[keyboard.apple]\nwindows_key = \"none\"\n").windows_keys.is_empty());
}

#[test]
fn every_modifier_key_says_what_it_really_does() {
    let lib = library("");
    let role = |k| lib.role_of(k);
    assert_eq!((role(Key::MetaLeft), role(Key::MetaRight)), (Some(Role::Cmd), Some(Role::Win)));
    assert_eq!((role(Key::ControlLeft), role(Key::AltRight)), (Some(Role::Ctrl), Some(Role::Opt)));
    // Windows sees right ⌃ and the mapped left ⌘ as one key.
    assert_eq!(role(Key::ControlRight), Some(Role::Cmd));
    assert_eq!(role(Key::CapsLock), None);
    let lib = library("version = 1\n[keyboard.apple]\nwindows_key = \"ControlRight\"\n");
    assert_eq!(
        (lib.role_of(Key::ControlRight), lib.role_of(Key::MetaRight)),
        (Some(Role::Win), Some(Role::Cmd))
    );
}

#[test]
fn the_sides_are_reported_and_the_right_keys_have_no_part() {
    let sides = |rows: &str| library(&format!("version = 1\n[keyboard.apple.roles.mac]\n{rows}")).sides;
    assert_eq!(library(&customized()).sides, Some(Sides::Both));
    assert_eq!(library("").sides, Some(Sides::Both));
    assert_eq!(sides("CapsLock = \"lctrl\"\n"), Some(Sides::Both));
    // Written by hand, without right ⌘: it is the Windows key anyway.
    assert_eq!(sides("AltRight = \"none\"\nControlRight = \"none\"\n"), Some(Sides::LeftOnly));
    // Something in between is neither.
    assert_eq!(sides("AltRight = \"none\"\n"), None);

    let left = apply(&customized(), &[Op::Sides(Sides::LeftOnly)]).unwrap();
    let lib = library(&left);
    assert_eq!(lib.sides, Some(Sides::LeftOnly));
    assert!(lib.problems.iter().all(|d| !d.is_error()), "{:?}", lib.problems);
    let role = |k| lib.role_of(k);
    assert_eq!((role(Key::AltRight), role(Key::ControlRight)), (None, None));
    assert_eq!((role(Key::MetaRight), role(Key::MetaLeft)), (Some(Role::Win), Some(Role::Cmd)));
    assert_eq!((role(Key::AltLeft), role(Key::ControlLeft)), (Some(Role::Opt), Some(Role::Ctrl)));
    // Another Windows key: right ⌘ does not turn into a Mac key again.
    let caps = apply(&left, &[Op::WindowsKey(vec![Key::CapsLock])]).unwrap();
    let lib = library(&caps);
    assert_eq!((lib.sides, lib.role_of(Key::MetaRight)), (Some(Sides::LeftOnly), None));
}

#[test]
fn an_app_is_known_by_its_program_file() {
    let lib = library("");
    let by_exe = |e: &str| lib.places.iter().find(|p| p.exes.iter().any(|x| x == e)).map(|p| p.name.as_str());
    assert_eq!(by_exe("chrome.exe"), Some("Google Chrome"));
    assert_eq!(by_exe("notion.exe"), None);
    // Only a terminal inside these is known, not the app: it can still get rules of its own.
    assert!(lib.places.iter().any(|p| p.name == "Cursor: terminal"));
    assert_eq!((by_exe("cursor.exe"), by_exe("orca.exe")), (None, None));
    assert_eq!(by_exe("code.exe"), Some("Visual Studio Code"));
}

#[test]
fn a_key_left_to_the_app_in_a_terminal_reads_as_what_the_app_gets() {
    let terminal = Scope::App("cursor-terminal".into());
    let lib = library("version = 1\n");
    let r = row(&lib, &terminal, "cmd+p");
    assert_eq!((r.title.as_str(), r.result.as_str()), ("Left to the app", "Ctrl+P"));
    // Written by hand, "unbind" means no rule: what the terminal does with every other Cmd key.
    let mine = "version = 1\n[app.cursor-terminal.bind]\n\"cmd+p\" = \"unbind\"\n";
    assert_eq!(engine_does(mine, Some("cursor-terminal"), "cmd+p"), "Nothing");
    assert_eq!(row(&library(mine), &terminal, "cmd+p").result, "Nothing");
}

#[test]
fn leaving_keys_to_one_app_gives_them_to_it_where_others_do_nothing() {
    let terminal = Scope::App("cursor-terminal".into());
    let there = |text: &str| engine_does(text, Some("cursor-terminal"), "cmd+s");
    let leave = |scope: &Scope| {
        apply("version = 1\n", &library("").plan_add(scope, t("cmd+s"), &What::PassThrough)).unwrap()
    };
    assert_eq!(there("version = 1\n"), "Nothing");
    let text = leave(&terminal);
    assert_eq!(there(&text), "Ctrl+S");
    assert_eq!(row(&library(&text), &terminal, "cmd+s").result, "Ctrl+S");
    // For every app it means no rule of ours, and a terminal still keeps the keys from its program.
    let text = leave(&Scope::Global);
    assert_eq!((engine_does(&text, None, "cmd+s").as_str(), there(&text).as_str()), ("Ctrl+S", "Nothing"));
}

#[test]
fn a_shipped_key_left_to_the_app_can_be_taken_back_from_a_wider_rule() {
    let terminal = Scope::App("cursor-terminal".into());
    let old = "version = 1\n[bind]\n\"cmd+p\" = \"doc.open\"\n";
    assert_eq!(row(&library(old), &terminal, "cmd+p").state, RowState::Off);
    let new = go(old, |l| row(l, &terminal, "cmd+p"), |_| Change::TurnOn);
    assert_eq!(engine_does(&new, Some("cursor-terminal"), "cmd+p"), "Ctrl+P");
    let lib = library(&new);
    let r = row(&lib, &terminal, "cmd+p");
    assert_eq!((r.state, r.result.as_str()), (RowState::On, "Ctrl+P"));
}

#[test]
fn user_apps_and_actions_are_listed() {
    let text = "version = 1\n[app.obsidian]\nname = \"Obsidian\"\nmatch.windows = { exe = [\"Obsidian.exe\"] }\n[app.obsidian.bind]\n\"cmd+e\" = { text = \"hi\" }\n[action.\"my.note\"]\ntitle = \"Quick note\"\nimpl.windows = { chord = \"win+alt+n\" }\n";
    let lib = library(text);
    assert!(lib.places.iter().any(|p| p.name == "Obsidian"));
    assert!(lib.actions.iter().any(|a| a.title == "Quick note" && a.result == "Win+Alt+N"));
    let r = row(&lib, &Scope::App("obsidian".into()), "cmd+e");
    assert_eq!((r.title.as_str(), &r.origin), ("Types text", &RowOrigin::Yours));
}

/// Whatever is clicked, in whatever order: the file stays valid, the edited row ends up where it was
/// put, no shipped shortcut disappears from the list, and resetting gives the first file back.
fn any_sequence_can_be_undone(seed: u64) {
    let keys = ["cmd+t", "cmd+f", "cmd+g", "opt+t", "cmd+w", "ctrl+cmd+k", "f16", "cmd+h", "opt+left"];
    let old = "version = 1\n[bind]\n".to_string();
    let mut n = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut pick = |max: usize| {
        n ^= n << 13;
        n ^= n >> 7;
        n ^= n << 17;
        (n % max as u64) as usize
    };
    let shipped: Vec<String> = library(&old).rows.iter().map(|r| r.title.clone()).collect();
    let mut text = old.clone();
    for step in 0..25 {
        let lib = library(&text);
        let rows: Vec<&Row> = lib
            .rows
            .iter()
            .filter(|r| r.scope == Scope::Global && keys.iter().any(|k| t(k) == r.trigger))
            .collect();
        let r = rows[pick(rows.len())];
        let to = t(keys[pick(keys.len())]);
        let change = match pick(6) {
            0 => Change::TurnOff,
            1 if r.state != RowState::On => Change::TurnOn,
            2 if r.origin != RowOrigin::Yours => Change::Reset,
            _ => Change::Save { to, place: Scope::Global, what: r.what.clone() },
        };
        let what = format!("seed {seed} step {step}: {} {change:?}", r.title);
        let new = apply(&text, &plan(&lib, r, &change)).unwrap_or_else(|e| panic!("{what}: {e}"));
        let after = library(&new);
        assert!(after.problems.is_empty(), "{what}: {:?}\n{new}", after.problems);
        if let Change::Save { .. } = change {
            assert!(
                after.rows.iter().any(|x| x.trigger == to && x.what == r.what && x.state == RowState::On),
                "{what}\n--- before\n{text}\n--- after\n{new}"
            );
        }
        for title in &shipped {
            assert!(after.rows.iter().any(|x| x.title == *title), "{what}: lost {title}\n{new}");
        }
        text = new;
    }
    for _ in 0..40 {
        let lib = library(&text);
        let Some(r) = lib.rows.iter().find(|r| r.origin != RowOrigin::Default) else { break };
        let change = if r.origin == RowOrigin::Yours { Change::Delete } else { Change::Reset };
        text = apply(&text, &plan(&lib, r, &change)).unwrap();
    }
    assert_eq!(text, old, "seed {seed}");
}

#[test]
fn any_sequence_of_changes_can_be_undone_1() {
    any_sequence_can_be_undone(1);
}

#[test]
fn any_sequence_of_changes_can_be_undone_2() {
    any_sequence_can_be_undone(2);
}

#[test]
fn any_sequence_of_changes_can_be_undone_3() {
    any_sequence_can_be_undone(3);
}

#[test]
fn any_sequence_of_changes_can_be_undone_4() {
    any_sequence_can_be_undone(4);
}

#[test]
fn fewer_places_means_it_stops_in_the_others() {
    let to_chrome = |r: &Row| Change::Save { to: r.trigger, place: chrome(), what: r.what.clone() };
    // A shipped shortcut.
    let old = customized();
    let new = go(&old, |l| titled(l, "New tab"), to_chrome);
    assert_eq!(engine_does(&new, Some("chrome"), "cmd+t"), "Ctrl+T");
    for app in [None, Some("edge")] {
        assert_eq!(engine_does(&new, app, "cmd+t"), "Nothing", "{app:?}");
    }
    let lib = library(&old);
    let clashes = check(&lib, &new, &chrome(), &t("cmd+t"), Some(titled(&lib, "New tab")));
    assert_eq!(clashes, [Clash::Warn("It stops working in other apps.".into())]);
    // One of the user's: it moves, with its notes.
    let mine = "version = 1\n[bind]\n# for work\n\"ctrl+cmd+j\" = \"edit.copy\"  # daily\n";
    let new = go(mine, |l| row(l, &Scope::Global, "ctrl+cmd+j"), to_chrome);
    assert_eq!(engine_does(&new, Some("chrome"), "ctrl+cmd+j"), "Ctrl+C");
    assert_eq!(engine_does(&new, Some("edge"), "ctrl+cmd+j"), "Nothing");
    assert!(new.contains("# for work\n\"ctrl+cmd+j\" = \"edit.copy\"  # daily"), "{new}");
    // And back to everywhere, on other keys and with another action.
    let back = go(
        &new,
        |l| row(l, &chrome(), "ctrl+cmd+j"),
        |_| Change::Save { to: t("ctrl+cmd+k"), place: Scope::Global, what: What::Action("edit.cut".into()) },
    );
    assert_eq!(engine_does(&back, Some("edge"), "ctrl+cmd+k"), "Ctrl+X");
    assert_eq!(library(&back).rows.iter().filter(|r| r.origin == RowOrigin::Yours).count(), 1, "{back}");
}

#[test]
fn more_places_need_no_warning() {
    let old = "version = 1\n[app.chrome.bind]\n\"ctrl+cmd+j\" = \"edit.copy\"\n";
    let lib = library(old);
    let r = row(&lib, &chrome(), "ctrl+cmd+j");
    let ops = plan(&lib, r, &Change::Save { to: r.trigger, place: Scope::Global, what: r.what.clone() });
    let new = apply(old, &ops).unwrap();
    assert_eq!(check(&lib, &new, &Scope::Global, &r.trigger, Some(r)), []);
    assert_eq!(engine_does(&new, Some("edge"), "ctrl+cmd+j"), "Ctrl+C");
}

/// Some actions need a normal window: in Windows Terminal the engine has nothing to send for them.
#[test]
fn what_a_terminal_cannot_do_is_refused_there() {
    let terminal = Scope::App("windows-terminal".into());
    let (base, chord) = (library("version = 1\n"), t("ctrl+opt+j"));
    let mut refused = 0;
    for a in base.actions.iter().filter(|a| a.app.is_none()) {
        let new =
            apply("version = 1\n", &base.plan_add(&terminal, chord, &What::Action(a.id.clone()))).unwrap();
        let (lib, engine) = (library(&new), engine_does(&new, Some("windows-terminal"), "ctrl+opt+j"));
        if engine.contains('{') {
            continue;
        }
        assert_eq!(row(&lib, &terminal, "ctrl+opt+j").result, engine, "{}", a.id);
        let no = check(&base, &new, &terminal, &chord, None).iter().any(|c| matches!(c, Clash::Refuse(_)));
        assert_eq!(no, engine == "Ctrl+Alt+J", "{}", a.id);
        refused += usize::from(no);
    }
    assert!(refused > 10, "{refused}");
    // A row of the user's for ⌘ keys: swallowed there, and the list says so.
    let mine = "version = 1\n[app.windows-terminal.bind]\n\"cmd+j\" = \"doc.save\"\n";
    assert_eq!(engine_does(mine, Some("windows-terminal"), "cmd+j"), "Nothing");
    assert_eq!(row(&library(mine), &terminal, "cmd+j").result, "Nothing");
}

#[test]
fn an_own_row_disabled_by_id_can_be_switched_on() {
    let old = format!("{}\n[rows]\ndisable = [\"U05a\"]\n", customized());
    assert_eq!(row(&library(&old), &Scope::Global, "opt+cmd+left").state, RowState::Off);
    let on = go(&old, |l| row(l, &Scope::Global, "opt+cmd+left"), |_| Change::TurnOn);
    assert_eq!(row(&library(&on), &Scope::Global, "opt+cmd+left").state, RowState::On);
}

#[test]
fn a_file_the_engine_ignores_says_why() {
    for text in [
        "[bind]\n\"cmd+j\" = \"edit.copy\"\n",
        "version = 2\n[bind]\n\"cmd+j\" = \"edit.copy\"\n",
        "version = 1\nrequires = \">=99\"\n",
    ] {
        assert!(library(text).rejected.is_some_and(|m| m.len() > 10), "{text}");
    }
    assert_eq!(library(&customized()).rejected, None);
    assert_eq!(library("version = 1\n").rejected, None);
}

#[test]
fn programs_samehands_stays_out_of_are_known() {
    let lib = library(&customized());
    for exe in ["mstsc.exe", "anydesk.exe", "vmware.exe"] {
        assert!(lib.left_alone.iter().any(|e| e == exe), "{exe}: {:?}", lib.left_alone);
    }
    assert!(!lib.left_alone.iter().any(|e| e == "chrome.exe"));
}
