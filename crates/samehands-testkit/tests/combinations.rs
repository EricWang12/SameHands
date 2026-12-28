//! A keyboard and the shortcuts of either system on a Windows PC.
//!
//! Windows shortcuts: every key reaches Windows as the keyboard map delivers it. The only key Same Hands
//! still presses itself is a right Ctrl that an older map moved out of ⌘'s way.
//! Mac shortcuts: the same from a Windows keyboard as from a Mac keyboard.

use samehands_config::edit::{Layout, Op, apply};
use samehands_config::shortcuts::library;
use samehands_core::{Convention, Key, Os, Role, Trigger, TriggerKey};
use samehands_testkit::*;

const MAC_KEYBOARD: &str = "version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"apple\"\n";
const WINDOWS_KEYBOARD: &str = "version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"pc\"\n";
/// Rows and choices that belong to Mac shortcuts.
const MAC_ROWS: &str = "[bind]\n\"shift+cmd+v\" = \"edit.paste_plain\"\n\"f17\" = \"media.volume_down\"\n\"tap:lopt\" = \"launcher.open\"\n[keyboard.apple]\nwindows_key = \"CapsLock\"\n";
const LEFT_ONLY: &str = "version = 1\n[keyboard.apple.roles.mac]\nMetaRight = \"none\"\nAltRight = \"none\"\nControlRight = \"none\"\n";

/// Program file, window class, class of the control with the keyboard.
type Place = (&'static str, &'static str, &'static str);
const XTERM: &str = "xterm-helper-textarea";
const TERMINALS: [Place; 5] = [
    ("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS", ""),
    ("cmd.exe", "ConsoleWindowClass", ""),
    ("Tabby.exe", "Chrome_WidgetWin_1", XTERM),
    ("Cursor.exe", "Chrome_WidgetWin_1", XTERM),
    ("Orca.exe", "Chrome_WidgetWin_1", XTERM),
];

#[track_caller]
fn stream(h: &mut Harness, keys: &str, sees: &str) {
    assert_eq!(h.run(keys), sees, "{keys}");
    h.assert_all_up();
    h.assert_engine_model_matches();
}

#[test]
fn on_a_mac_keyboard_the_keys_beside_the_space_bar_are_ctrl_win_and_alt() {
    for text in [MAC_KEYBOARD.to_string(), format!("{MAC_KEYBOARD}{MAC_ROWS}")] {
        let mut h = Harness::new(config(Some(&text), true));
        // ⌘ is Alt, ⌥ is the Windows key, ⌃ is Ctrl.
        stream(&mut h, "v MetaLeft v Tab ^ Tab ^ MetaLeft", "=LAlt↓ =Tab↓ =Tab↑ =LAlt↑");
        stream(&mut h, "v AltLeft v KeyE ^ KeyE ^ AltLeft", "=LWin↓ =E↓ =E↑ =LWin↑");
        stream(&mut h, "v ControlLeft v KeyC ^ KeyC ^ ControlLeft", "=LCtrl↓ =C↓ =C↑ =LCtrl↑");
        stream(&mut h, "v MetaRight v F4 ^ F4 ^ MetaRight", "=RAlt↓ =F4↓ =F4↑ =RAlt↑");
        stream(&mut h, "v AltRight ^ AltRight", "=RWin↓ =RWin↑");
        stream(&mut h, "v ControlRight v KeyV ^ KeyV ^ ControlRight", "=RCtrl↓ =V↓ =V↑ =RCtrl↑");
        // Keys that Mac shortcuts give another meaning.
        for (keys, sees) in [
            ("v MetaLeft v KeyC ^ KeyC ^ MetaLeft", "=LAlt↓ =C↓ =C↑ =LAlt↑"),
            ("v MetaLeft v ArrowLeft ^ ArrowLeft ^ MetaLeft", "=LAlt↓ =Left↓ =Left↑ =LAlt↑"),
            ("v MetaLeft v Escape ^ Escape ^ MetaLeft", "=LAlt↓ =Escape↓ =Escape↑ =LAlt↑"),
            ("v ControlLeft v KeyA ^ KeyA ^ ControlLeft", "=LCtrl↓ =A↓ =A↑ =LCtrl↑"),
            ("v AltLeft ^ AltLeft", "=LWin↓ =LWin↑"),
            ("v F17 ^ F17", "=F17↓ =F17↑"),
            ("v CapsLock ^ CapsLock", "=CapsLock↓ =CapsLock↑"),
        ] {
            stream(&mut h, keys, sees);
        }
        stream(
            &mut h,
            "v ShiftLeft v MetaLeft v KeyV ^ KeyV ^ MetaLeft ^ ShiftLeft",
            "=LShift↓ =LAlt↓ =V↓ =V↑ =LAlt↑ =LShift↑",
        );
    }
}

/// A Mac keyboard can keep its layout: ⌘ is the Windows key and ⌥ is Alt.
#[test]
fn a_keyboard_that_keeps_its_layout_does_windows_shortcuts_by_itself() {
    for text in [WINDOWS_KEYBOARD, &as_printed(MAC_KEYBOARD)] {
        let mut h = Harness::new(config(Some(text), true));
        for (key, name) in [
            ("ControlLeft", "LCtrl"),
            ("MetaLeft", "LWin"),
            ("AltLeft", "LAlt"),
            ("AltRight", "RAlt"),
            ("MetaRight", "RWin"),
            ("ControlRight", "RCtrl"),
            ("ShiftLeft", "LShift"),
        ] {
            let keys = format!("v {key} v KeyC ^ KeyC ^ {key}");
            stream(&mut h, &keys, &format!("={name}↓ =C↓ =C↑ ={name}↑"));
            stream(&mut h, &format!("v {key} ^ {key}"), &format!("={name}↓ ={name}↑"));
        }
    }
}

/// The map of the Mac shortcuts is still active, and nothing is translated on top of it.
#[test]
fn before_the_restart_the_old_map_is_all_that_is_left() {
    for text in [MAC_KEYBOARD, WINDOWS_KEYBOARD] {
        let mut h = Harness::new(config_with_map(Some(text), Some(config_map("version = 1\n"))));
        stream(&mut h, "v MetaLeft v KeyC ^ KeyC ^ MetaLeft", "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
        stream(&mut h, "v MetaLeft v ArrowLeft ^ ArrowLeft ^ MetaLeft", "=RCtrl↓ =Left↓ =Left↑ =RCtrl↑");
        stream(&mut h, "v AltLeft v Tab ^ Tab ^ AltLeft", "=LAlt↓ =Tab↓ =Tab↑ =LAlt↑");
    }
}

/// "Left side only" had moved right ⌃ to a scan of its own; it goes on working until the Restart.
#[test]
fn a_right_ctrl_that_was_moved_goes_on_working_until_the_restart() {
    for text in [MAC_KEYBOARD, WINDOWS_KEYBOARD] {
        let mut h = Harness::new(config_with_map(Some(text), Some(config_map(LEFT_ONLY))));
        stream(&mut h, "v ControlRight v KeyC ^ KeyC ^ ControlRight", "+RCtrl↓ =C↓ =C↑ -RCtrl↑");
    }
}

/// ⌘ or ⌃ with every letter, and every shortcut Same Hands ships.
fn chords() -> Vec<Trigger> {
    let letters = ('a'..='z').flat_map(|c| [format!("cmd+{c}"), format!("ctrl+{c}")]);
    let letters = letters.map(|c| Trigger::parse(&c, Convention::Mac).unwrap().0);
    let shipped = library("", Os::Windows);
    assert!(shipped.rows.len() > 100);
    letters.chain(shipped.rows.iter().map(|r| r.trigger)).collect()
}

/// Settings for Mac shortcuts, and the keys that are ⌘ and ⌥ left of the space bar with them.
fn for_mac_shortcuts() -> [(String, Key, Key); 3] {
    let pc = "version = 1\n[profile]\nkeyboard = \"pc\"\n";
    [
        ("version = 1\n".into(), Key::MetaLeft, Key::AltLeft),
        (pc.into(), Key::AltLeft, Key::MetaLeft),
        (as_printed(pc), Key::MetaLeft, Key::AltLeft),
    ]
}

fn as_printed(text: &str) -> String {
    apply(text, &[Op::Layout(Layout::AsPrinted)], Os::Windows).unwrap()
}

/// What Windows sees of `t` when these keys are ⌘ and ⌥.
fn press(h: &mut Harness, t: &Trigger, command: Key, option: Key) -> String {
    let key = |r: Role| match r {
        Role::Cmd => command,
        Role::Opt => option,
        Role::Ctrl => Key::ControlLeft,
        _ => Key::ShiftLeft,
    };
    let held = [Role::Ctrl, Role::Opt, Role::Shift, Role::Cmd];
    let mut keys: Vec<Key> = held.into_iter().filter(|r| t.roles.contains(*r)).map(key).collect();
    keys.push(match t.key {
        TriggerKey::Key(k) => k,
        TriggerKey::Tap { role, .. } => key(role),
    });
    let down = keys.iter().map(|k| format!("v {}", k.code()));
    let up = keys.iter().rev().map(|k| format!("^ {}", k.code()));
    let seen = h.run(&down.chain(up).collect::<Vec<_>>().join(" "));
    h.assert_all_up();
    seen
}

/// Press all of them on a Mac keyboard and on a Windows keyboard with either layout.
fn same_from_both_keyboards(place: Option<Place>) {
    let keyboards = for_mac_shortcuts();
    let mut all = keyboards.each_ref().map(|(text, ..)| {
        let mut h = Harness::new(config(Some(text), true));
        if let Some((exe, class, control)) = place {
            h.focus_control(exe, class, control);
        }
        h
    });
    for t in chords() {
        // Right ⌥ is the same key on both keyboards.
        for right in [None, Some(Key::AltRight)] {
            let each = all.iter_mut().zip(&keyboards);
            let seen: Vec<_> =
                each.map(|(h, (_, cmd, opt))| press(h, &t, *cmd, right.unwrap_or(*opt))).collect();
            assert!(seen.iter().all(|s| *s == seen[0]), "{} {right:?} {place:?}: {seen:#?}", t.canonical());
        }
    }
}

#[test]
fn mac_shortcuts_do_the_same_from_both_keyboards() {
    same_from_both_keyboards(None);
}

#[test]
fn mac_shortcuts_in_terminals_are_the_same_from_both_keyboards() {
    for t in TERMINALS {
        same_from_both_keyboards(Some(t));
    }
}

#[test]
fn windows_shortcuts_in_terminals_are_left_alone() {
    // The key beside the space bar.
    for (text, alt) in [(MAC_KEYBOARD, "MetaLeft"), (WINDOWS_KEYBOARD, "AltLeft")] {
        for (exe, class, control) in TERMINALS {
            let mut h = Harness::new(config(Some(text), true));
            h.focus_control(exe, class, control);
            for k in ['A', 'B', 'C', 'D', 'V', 'Z'] {
                let keys = |held: &str| format!("v {held} v Key{k} ^ Key{k} ^ {held}");
                stream(&mut h, &keys("ControlLeft"), &format!("=LCtrl↓ ={k}↓ ={k}↑ =LCtrl↑"));
                stream(&mut h, &keys(alt), &format!("=LAlt↓ ={k}↓ ={k}↑ =LAlt↑"));
            }
        }
    }
}

/// Another keyboard or layout needs a restart. Until then, the keys that did the shortcuts go on.
#[test]
fn before_the_restart_the_old_layout_goes_on_working() {
    let all = for_mac_shortcuts();
    for (old, command, option) in &all {
        let map = config_map(old);
        let mut before = Harness::new(config(Some(old), true));
        for (new, ..) in &all {
            let mut h = Harness::new(config_with_map(Some(new), Some(map.clone())));
            for t in chords() {
                let was = press(&mut before, &t, *command, *option);
                assert_eq!(press(&mut h, &t, *command, *option), was, "{}\n{old}\n{new}", t.canonical());
            }
        }
    }
}

/// Right of the space bar nothing changes on a Windows keyboard.
#[test]
fn the_right_side_of_a_windows_keyboard_stays_what_it_is() {
    let [_, copied, printed] = for_mac_shortcuts();
    for (text, command, option) in [copied, printed] {
        let mut h = Harness::new(config(Some(&text), true));
        let with = |key: Key, letter: &str| format!("v {0} v {letter} ^ {letter} ^ {0}", key.code());
        stream(&mut h, &with(command, "KeyC"), "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
        stream(&mut h, &with(option, "KeyE"), "=LAlt↓ =E↓ =E↑ =LAlt↑");
        stream(&mut h, "v MetaRight ^ MetaRight", "=RWin↓ =RWin↑");
        stream(&mut h, &with(Key::MetaRight, "KeyE"), "=RWin↓ =E↓ =E↑ =RWin↑");
        // AltGr+E is € on a German keyboard.
        stream(&mut h, &with(Key::AltRight, "KeyE"), "=RAlt↓ =E↓ =E↑ =RAlt↑");
    }
}

/// Some Windows keyboards have a Windows key on the left only.
#[test]
fn the_left_windows_key_can_stay_the_windows_key() {
    let text = "version = 1\n[profile]\nkeyboard = \"pc\"\n[keyboard.pc]\nwindows_key = \"MetaLeft\"\n";
    let mut h = Harness::new(config(Some(text), true));
    stream(&mut h, "v MetaLeft ^ MetaLeft", "=LWin↓ =LWin↑");
    stream(&mut h, "v AltLeft v KeyC ^ KeyC ^ AltLeft", "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
}
