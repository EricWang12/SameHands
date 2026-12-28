//! Esc is for whatever is in front (a menu, a panel, a dialog), whatever keys are still held. One rule
//! for all of them: nothing here knows which menu is open.

use samehands_core::{Key, KeySet};
use samehands_testkit::*;

const APPS: &[(&str, &str)] = &[
    ("notepad.exe", "Notepad"),
    ("chrome.exe", "Chrome_WidgetWin_1"),
    ("explorer.exe", "CabinetWClass"),
    ("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS"),
    ("Code.exe", "Chrome_WidgetWin_1"),
];

const HELD: &[&str] = &["ControlLeft", "AltLeft", "ShiftLeft", "MetaLeft"];

fn down(keys: &[&str]) -> String {
    keys.iter().map(|k| format!("v {k} ")).collect()
}

fn up(keys: &[&str]) -> String {
    keys.iter().rev().map(|k| format!("^ {k} ")).collect()
}

/// Holds Esc for a moment. For each Esc Windows sees: the modifiers down with it (either side).
fn press_esc(h: &mut Harness) -> Vec<Vec<String>> {
    let (mut now, from): (KeySet, usize) = (h.os.down, h.os.log.len());
    h.run("v Escape r Escape ^ Escape");
    let mut seen = Vec::new();
    for e in &h.os.log[from..] {
        let (key, up) = match e {
            OsEvent::Native { key, up } | OsEvent::Injected { key, up } => (*key, *up),
            _ => continue,
        };
        match up {
            true => now.remove(key),
            false if key == Key::Escape => {
                let mut with: Vec<String> =
                    now.iter().filter(|k| k.is_modifier()).map(|k| short(k)[1..].to_string()).collect();
                with.sort();
                seen.push(with);
                false
            }
            false => now.insert(key),
        };
    }
    seen
}

/// The Alt or Windows key that Same Hands holds down for a switcher.
fn switcher(h: &Harness) -> Option<Key> {
    [Key::AltLeft, Key::AltRight, Key::MetaLeft, Key::MetaRight]
        .into_iter()
        .find(|k| h.os.down.contains(*k) && h.os.injected_balance.get(&k.0).is_some_and(|n| *n > 0))
}

/// Every key with every set of held keys, whether it is a shortcut or not: Esc, pressed before the keys
/// are up, arrives once and alone. A switcher (⌘Tab, ⌘Space) ends instead.
#[test]
fn escape_arrives_alone_after_any_shortcut() {
    let mut wrong = Vec::new();
    for mut h in [Harness::default_map(), Harness::option_held_back()] {
        for (exe, class) in APPS {
            h.focus_exe(exe, class);
            for set in 1..1 << HELD.len() {
                let held: Vec<&str> =
                    (0..HELD.len()).filter(|i| set & (1 << i) != 0).map(|i| HELD[i]).collect();
                if held == ["ShiftLeft"] {
                    continue; // typing capitals is no shortcut
                }
                for key in Key::all().filter(|k| !k.is_modifier() && *k != Key::Escape) {
                    h.run(&format!("{}v {} ^ {1}", down(&held), key.code()));
                    let switcher = switcher(&h);
                    let seen = press_esc(&mut h);
                    let ok = match switcher {
                        Some(k) => !h.os.down.contains(k),
                        None => seen == [Vec::<String>::new()],
                    };
                    if !ok {
                        wrong.push(format!("{exe}: {} {} then Esc: {seen:?}", held.join(" "), key.code()));
                    }
                    h.run(&up(&held));
                    h.assert_all_up();
                    h.assert_engine_model_matches();
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} cases, such as\n{}", wrong.len(), wrong[..wrong.len().min(12)].join("\n"));
}

/// Pressed with fresh keys, only Control (Windows' own Start and Task Manager) and ⌥⌘Esc (Force Quit)
/// mean something else.
#[test]
fn escape_arrives_alone_with_command_or_option() {
    for mut h in [Harness::default_map(), Harness::option_held_back()] {
        for (exe, class) in APPS {
            h.focus_exe(exe, class);
            for set in 1..1 << HELD.len() {
                let held: Vec<&str> =
                    (0..HELD.len()).filter(|i| set & (1 << i) != 0).map(|i| HELD[i]).collect();
                h.run(&down(&held));
                let seen = press_esc(&mut h);
                let with: &[&str] = match held.as_slice() {
                    ["ControlLeft"] => &["Ctrl"],
                    ["ShiftLeft"] => &["Shift"],
                    ["ControlLeft", "ShiftLeft"] | ["AltLeft", "MetaLeft"] => &["Ctrl", "Shift"],
                    _ => &[],
                };
                assert!(seen.iter().all(|s| s == with) && !seen.is_empty(), "{exe}: {held:?}: {seen:?}");
                h.run(&up(&held));
                h.assert_all_up();
            }
        }
    }
}

#[test]
fn a_key_pressed_after_the_shortcut_starts_a_new_one() {
    let mut h = Harness::default_map();
    h.run("v MetaLeft v KeyC ^ KeyC v AltLeft");
    assert_eq!(press_esc(&mut h), [["Ctrl", "Shift"]], "⌥⌘Esc is Task Manager");
    h.run("^ AltLeft ^ MetaLeft");
    h.assert_all_up();
}

#[test]
fn your_own_shortcut_with_escape_wins_every_time() {
    let user = "version = 1\n[bind]\n\"cmd+escape\" = \"edit.copy\"\n";
    let mut h = Harness::new(config(Some(user), true));
    h.run("v MetaLeft");
    for _ in 0..2 {
        assert!(h.run("v Escape ^ Escape").contains("C↓"));
    }
    h.run("v KeyB ^ KeyB");
    assert_eq!(press_esc(&mut h), [Vec::<String>::new()], "but not right after another shortcut");
    h.run("^ MetaLeft");
    h.assert_all_up();
}

#[test]
fn escape_ends_the_input_switcher_and_does_nothing_else() {
    let mut h = Harness::default_map();
    let open = h.run("v MetaLeft v Space ^ Space");
    assert!(open.contains("+LWin↓ +Space↓ -Space↑") && !open.contains("-LWin↑"), "{open}");
    assert_eq!(press_esc(&mut h), Vec::<Vec<String>>::new(), "the app behind it must not get it");
    assert!(!h.os.down.contains(Key::MetaLeft), "the switcher is closed");
    h.run("^ MetaLeft");
    h.assert_all_up();
}

/// Right ⌘ is the Windows key: Windows closes its panels itself while that is held, and Win+Esc leaves
/// Magnifier. Remote desktops get every key as pressed. ⇧Esc after a capital letter is still ⇧Esc.
#[test]
fn what_is_not_ours_stays() {
    let mut h = Harness::default_map();
    h.run("v MetaRight v Period ^ Period");
    assert!(press_esc(&mut h).iter().all(|s| s == &["Win"]));
    h.run("^ MetaRight v ShiftLeft v KeyA ^ KeyA");
    assert!(press_esc(&mut h).iter().all(|s| s == &["Shift"]));
    h.run("^ ShiftLeft");
    h.focus_exe("mstsc.exe", "TscShellContainerClass");
    h.run("v MetaLeft v KeyC ^ KeyC");
    assert!(press_esc(&mut h).iter().all(|s| s == &["Ctrl"]));
    h.run("^ MetaLeft");
    h.assert_all_up();
}
