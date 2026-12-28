//! A keyboard and the shortcuts of either system on a Windows PC: which keyboard map each pair needs,
//! and which keys play a part in Same Hands' own shortcuts.

use samehands_config::edit::{self, EditError, Layout, Op, Sides};
use samehands_config::explain::{ContextSel, explain};
use samehands_config::shortcuts::{self, Library};
use samehands_config::{
    AdvisoryFacts, CompileOutput, FileKind, HostFacts, ScancodeMap, Severity, SourceFile, builtin, compile,
    with_builtins,
};
use samehands_core::config::Gate;
use samehands_core::context::AppFacts;
use samehands_core::{Convention, Key, Os, Role};

fn apply(text: &str, ops: &[Op]) -> Result<String, EditError> {
    edit::apply(text, ops, Os::Windows)
}

fn library(text: &str) -> Library {
    shortcuts::library(text, Os::Windows)
}

/// A settings file with rows of every kind.
const CUSTOMIZED: &str = include_str!("fixtures/customized.toml");

fn run(text: &str, active: Option<ScancodeMap>) -> CompileOutput {
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, text)]);
    let facts = HostFacts { active_map: active, ..HostFacts::default() };
    compile(&files, &facts, &AdvisoryFacts::default(), 1, true)
}

fn wanted(text: &str) -> ScancodeMap {
    run(text, None).keyboard.desired_map
}

/// `text` for this keyboard and these shortcuts.
fn with(text: &str, keyboard: &str, shortcuts: Convention) -> String {
    apply(text, &[Op::Keyboard(keyboard.into()), Op::Shortcuts(shortcuts)]).unwrap()
}

fn windows(keyboard: &str) -> String {
    with(CUSTOMIZED, keyboard, Convention::Win)
}

#[test]
fn a_mac_keyboard_gets_ctrl_win_and_alt_where_a_windows_keyboard_has_them() {
    let map = wanted(&windows("apple"));
    // fn ⌃ ⌥ ⌘ space ⌘ ⌥ ⌃
    let row = [
        (Key::ControlLeft, Key::ControlLeft),
        (Key::AltLeft, Key::MetaLeft),
        (Key::MetaLeft, Key::AltLeft),
        (Key::MetaRight, Key::AltRight),
        (Key::AltRight, Key::MetaRight),
        (Key::ControlRight, Key::ControlRight),
    ];
    for (key, is) in row {
        assert_eq!(map.produces(key), Some(is), "{}", key.code());
    }
    assert_eq!(map.to_hex(), "00000000 00000000 05000000 5BE03800 5CE038E0 38005BE0 38E05CE0 00000000");
}

#[test]
fn a_windows_keyboard_with_windows_shortcuts_needs_nothing() {
    assert!(wanted(&windows("pc")).is_empty());
}

/// The part each key of a Windows keyboard's bottom row plays, left to right.
fn row(text: &str) -> [Option<Role>; 6] {
    let lib = library(text);
    [Key::ControlLeft, Key::MetaLeft, Key::AltLeft, Key::AltRight, Key::MetaRight, Key::ControlRight]
        .map(|k| lib.role_of(k))
}

/// ⌃ ⌥ ⌘ left of the space bar, in the places of a Mac keyboard. Right of it the keys stay what they say:
/// Alt types characters in many languages, and the Windows key is the Windows key. Right Ctrl shares its
/// scan code with ⌘, as on a Mac keyboard.
#[test]
fn mac_shortcuts_copy_the_mac_layout_to_a_windows_keyboard() {
    use Role::{Cmd, Ctrl, Opt, Win};
    let text = with(CUSTOMIZED, "pc", Convention::Mac);
    assert_eq!(row(&text), [Ctrl, Opt, Cmd, Opt, Win, Cmd].map(Some));
    assert_eq!(wanted(&text).to_hex(), "00000000 00000000 03000000 1DE03800 38005BE0 00000000");
}

/// The Windows key is ⌘ and Alt is ⌥, as on a Mac with a Windows keyboard. That takes the same map as a
/// Mac keyboard.
#[test]
fn a_windows_keyboard_can_keep_its_layout_for_mac_shortcuts() {
    use Role::{Cmd, Ctrl, Opt, Win};
    let copied = with(CUSTOMIZED, "pc", Convention::Mac);
    let kept = apply(&copied, &[Op::Layout(Layout::AsPrinted)]).unwrap();
    assert_eq!(row(&kept), [Ctrl, Cmd, Opt, Opt, Win, Cmd].map(Some));
    assert_eq!(wanted(&kept), wanted(CUSTOMIZED));
    assert_eq!(apply(&kept, &[Op::Layout(Layout::Copied)]).unwrap(), copied);
}

/// ⌘ is the Windows key and ⌥ is Alt: what Windows makes of a Mac keyboard by itself.
#[test]
fn a_mac_keyboard_can_keep_its_layout_for_windows_shortcuts() {
    let copied = windows("apple");
    let kept = apply(&copied, &[Op::Layout(Layout::AsPrinted)]).unwrap();
    assert!(wanted(&kept).is_empty());
    assert_eq!(apply(&kept, &[Op::Layout(Layout::Copied)]).unwrap(), copied);
}

#[test]
fn the_layout_in_the_file_is_known() {
    let layout = |keyboard: &str, shortcuts, rows: &str| {
        let table = if shortcuts == Convention::Win { "win" } else { "mac" };
        let text = with("version = 1\n", keyboard, shortcuts);
        library(&format!("{text}[keyboard.{keyboard}.roles.{table}]\n{rows}")).layout
    };
    let (mac, win) = (Convention::Mac, Convention::Win);
    assert_eq!(layout("pc", mac, ""), Some(Layout::Copied));
    assert_eq!(layout("pc", mac, "MetaLeft = \"lcmd\"\nAltLeft = \"lopt\"\n"), Some(Layout::AsPrinted));
    assert_eq!(layout("pc", mac, "MetaLeft = \"lopt\"\nCapsLock = \"lctrl\"\n"), Some(Layout::Copied));
    // Something in between is neither.
    assert_eq!(layout("pc", mac, "MetaLeft = \"lcmd\"\n"), None);
    assert_eq!(layout("pc", mac, "AltLeft = \"none\"\n"), None);
    assert_eq!(layout("pc", mac, "MetaLeft = \"lcmd\"\nAltLeft = \"none\"\n"), None);

    assert_eq!(layout("apple", win, ""), Some(Layout::Copied));
    let all = |[a, b, c, d]: [&str; 4]| {
        format!("MetaLeft = \"{a}\"\nAltLeft = \"{b}\"\nMetaRight = \"{c}\"\nAltRight = \"{d}\"\n")
    };
    assert_eq!(layout("apple", win, &all(["none"; 4])), Some(Layout::AsPrinted));
    assert_eq!(layout("apple", win, &all(["lwin", "lalt", "rwin", "ralt"])), Some(Layout::AsPrinted));
    assert_eq!(layout("apple", win, "MetaLeft = \"none\"\nAltLeft = \"none\"\n"), None);
}

/// Another Windows key leaves ⌘ and ⌥ where they are, unless it is one of them.
#[test]
fn another_key_can_be_the_windows_key_in_both_layouts() {
    use Role::{Cmd, Ctrl, Opt, Win};
    let text = with(builtin::STARTER, "pc", Convention::Mac);
    for (layout, left, option) in [
        (Layout::Copied, [Ctrl, Opt, Cmd], Key::MetaLeft),
        (Layout::AsPrinted, [Ctrl, Cmd, Opt], Key::AltLeft),
    ] {
        let with_key = |key| apply(&text, &[Op::Layout(layout), Op::WindowsKey(vec![key])]).unwrap();
        for key in [Key::MetaRight, Key::AltRight, Key::ControlRight, Key::CapsLock] {
            let text = with_key(key);
            assert_eq!(row(&text)[..3], left.map(Some), "{layout:?} {key:?}");
            let lib = library(&text);
            assert_eq!(lib.role_of(key), Some(Win), "{layout:?} {key:?}");
            assert_eq!(lib.map.produces(Key::MetaRight), Some(Key::MetaRight), "stays what it is");
        }
        let left = left.map(|role| Some(if role == Opt { Win } else { role }));
        let row = row(&with_key(option));
        assert_eq!((&row[..3], row[3]), (&left[..], Some(Opt)), "{layout:?}");
    }
}

/// Without a ⌘ key no Mac shortcut works, so the last one is not on offer as the Windows key.
#[test]
fn the_last_command_key_cannot_be_the_windows_key() {
    let pc = Op::Keyboard("pc".into());
    let settings = [
        (vec![], None),
        (vec![Op::WindowsKey(vec![Key::CapsLock])], None),
        (vec![Op::Sides(Sides::LeftOnly)], Some(Key::MetaLeft)),
        (vec![pc.clone()], Some(Key::AltLeft)),
        (vec![pc.clone(), Op::WindowsKey(vec![Key::MetaLeft])], Some(Key::AltLeft)),
        (vec![pc, Op::Layout(Layout::AsPrinted)], Some(Key::MetaLeft)),
    ];
    for (ops, last) in settings {
        let text = apply(builtin::STARTER, &ops).unwrap();
        let lib = library(&text);
        let row = [Key::ControlLeft, Key::MetaLeft, Key::AltLeft, Key::AltRight, Key::MetaRight];
        for key in row.into_iter().chain([Key::ControlRight, Key::CapsLock]) {
            let then = library(&apply(&text, &[Op::WindowsKey(vec![key])]).unwrap());
            assert_eq!(then.command().is_none(), last == Some(key), "{key:?} {ops:?}");
            assert_eq!(lib.can_be_windows_key(key), last != Some(key), "{key:?} {ops:?}");
        }
    }
}

/// A choice that needs a key for ⌘ takes it back. The key for the Start menu is then on the right.
#[test]
fn a_key_that_becomes_command_is_not_the_windows_key_any_more() {
    let pc = Op::Keyboard("pc".into());
    let choices = [
        (vec![pc.clone()], Key::MetaLeft, Op::Layout(Layout::AsPrinted)),
        (vec![pc, Op::Layout(Layout::AsPrinted)], Key::AltLeft, Op::Layout(Layout::Copied)),
        (vec![], Key::MetaLeft, Op::Sides(Sides::LeftOnly)),
    ];
    for (before, key, choice) in choices {
        let text = apply(builtin::STARTER, &before).unwrap();
        let then =
            |keys: &[Key]| library(&apply(&text, &[Op::WindowsKey(keys.to_vec()), choice.clone()]).unwrap());
        let one = then(&[key]);
        assert_eq!((one.command(), &one.windows_keys[..]), (Some(key), &[Key::MetaRight][..]), "{choice:?}");
        let two = then(&[key, Key::CapsLock]);
        assert_eq!((two.command(), &two.windows_keys[..]), (Some(key), &[Key::CapsLock][..]), "{choice:?}");
        // Another key keeps its part, and so does no key at all.
        for others in [vec![Key::AltRight], vec![]] {
            assert_eq!(then(&others).windows_keys, others, "{choice:?}");
        }
    }
}

/// The left one, if there is one: most shortcuts are for that hand.
#[test]
fn the_command_key_is_known() {
    let command = |ops: &[Op]| library(&apply(builtin::STARTER, ops).unwrap()).command();
    assert_eq!(command(&[]), Some(Key::MetaLeft));
    assert_eq!(command(&[Op::WindowsKey(vec![])]), Some(Key::MetaLeft));
    assert_eq!(command(&[Op::WindowsKey(vec![Key::MetaLeft])]), Some(Key::MetaRight));
    let pc = Op::Keyboard("pc".into());
    assert_eq!(command(std::slice::from_ref(&pc)), Some(Key::AltLeft));
    assert_eq!(command(&[pc.clone(), Op::Layout(Layout::AsPrinted)]), Some(Key::MetaLeft));
    assert_eq!(command(&[pc, Op::WindowsKey(vec![Key::AltLeft])]), None);
}

/// Each keyboard keeps the choices that were made for it.
#[test]
fn the_choices_for_one_keyboard_do_not_reach_the_other() {
    let ops = [Op::WindowsKey(vec![Key::CapsLock]), Op::Sides(Sides::LeftOnly)];
    let mac = apply(CUSTOMIZED, &ops).unwrap();
    let there = with(&mac, "pc", Convention::Mac);
    let lib = library(&there);
    assert_eq!((lib.windows_keys, lib.sides), (vec![Key::MetaRight], Some(Sides::Both)));
    let ops = [Op::Layout(Layout::AsPrinted), Op::WindowsKey(vec![Key::AltRight])];
    let there = apply(&there, &ops).unwrap();
    let back = with(&there, "apple", Convention::Mac);
    assert_eq!(wanted(&back), wanted(&mac));
    let lib = library(&back);
    assert_eq!((lib.windows_keys, lib.sides), (vec![Key::CapsLock], Some(Sides::LeftOnly)));
    assert_eq!(with(&back, "pc", Convention::Mac), there);
}

/// How a file spells its rows says nothing about whose shortcuts the keys are for.
#[test]
fn the_left_side_alone_is_possible_in_every_spelling() {
    for keyboard in ["apple", "pc"] {
        for convention in ["mac", "win"] {
            let text =
                format!("version = 1\n[profile]\nconvention = \"{convention}\"\nkeyboard = \"{keyboard}\"\n");
            let left = apply(&text, &[Op::Sides(Sides::LeftOnly)]).unwrap();
            assert_eq!(library(&left).sides, Some(Sides::LeftOnly), "{keyboard} {convention}");
            assert_eq!(apply(&left, &[Op::Sides(Sides::Both)]).unwrap(), text);
        }
    }
}

#[test]
fn windows_shortcuts_are_never_translated() {
    let mac_map = wanted(builtin::STARTER);
    for keyboard in ["apple", "pc"] {
        let text = windows(keyboard);
        for active in [None, Some(mac_map.clone()), Some(wanted(&text))] {
            let out = run(&text, active);
            assert_eq!(out.config.keyboard.id, keyboard);
            let playing: Vec<_> = Key::all().filter(|k| out.config.keyboard.role_of(*k).is_some()).collect();
            assert!(playing.is_empty(), "{keyboard}: {playing:?}");
            // Nothing to wait for either: keys that are left alone work before the Restart.
            assert_eq!(out.config.below_hook.gate, Gate::Open);
        }
    }
}

/// An app is asked which of its parts has the keyboard, because Mac shortcuts differ in its terminal.
#[test]
fn with_windows_shortcuts_no_app_is_asked_for_the_part_with_the_keyboard() {
    let own = "version = 1\n[app.kiro-terminal]\ngroups = [\"terminals\"]\n\
               match.windows = [{ exe = \"kiro.exe\", focus_class = \"xterm-helper-textarea\" }]\n";
    for keyboard in ["apple", "pc"] {
        for exe_name in ["cursor.exe", "kiro.exe"] {
            let app = AppFacts { exe_name: exe_name.into(), ..AppFacts::default() };
            let asked =
                |shortcuts| run(&with(own, keyboard, shortcuts), None).config.resolver.reads_focus(&app);
            assert!(asked(Convention::Mac), "{exe_name} {keyboard}");
            assert!(!asked(Convention::Win), "{exe_name} {keyboard}");
        }
    }
}

/// PowerToys Keyboard Manager and Same Hands get in each other's way only where both change shortcuts.
#[test]
fn the_engine_steps_aside_for_powertoys_only_when_it_translates() {
    let runs_beside_it = |text: &str| run(text, None).config.engine.powertoys_kbm_active;
    assert!(!runs_beside_it(CUSTOMIZED));
    assert!(runs_beside_it(&windows("apple")) && runs_beside_it(&windows("pc")));
}

#[test]
fn explain_says_that_windows_shortcuts_are_left_alone() {
    let says = |text: &str| explain(&run(text, None), "cmd+c", &ContextSel::Global, true, "active").unwrap();
    assert!(says(CUSTOMIZED).contains("edit.copy"));
    let s = says(&windows("apple"));
    assert!(s.contains("Windows shortcuts") && s.contains("shortcuts = \"mac\""), "{s}");
    assert!(!s.contains("edit.copy") && !s.contains("under [bind]"), "{s}");
}

#[test]
fn both_kinds_of_shortcuts_are_a_setting_without_complaints() {
    let pairs = ["apple", "pc"].map(|k| [(k, Convention::Mac), (k, Convention::Win)]);
    let choices = [vec![], vec![Op::WindowsKey(vec![Key::CapsLock])], vec![Op::WindowsKey(vec![])]];
    let all = pairs.iter().flatten().flat_map(|p| choices.iter().map(move |c| (*p, c)));
    for text in [builtin::STARTER, CUSTOMIZED] {
        for ((keyboard, shortcuts), ops) in all.clone() {
            let text = apply(&with(text, keyboard, shortcuts), ops).unwrap();
            let out = run(&text, Some(wanted(&text)));
            let bad: Vec<String> = out
                .diagnostics
                .iter()
                // Two ⌘ keys arrive as one: known, and what the user asked for.
                .filter(|d| d.severity >= Severity::Warning && d.code != "SH6004")
                .map(|d| d.to_string())
                .collect();
            assert!(bad.is_empty(), "{keyboard} {shortcuts:?} {ops:?}:\n{}", bad.join("\n"));
            assert_eq!(library(&text).habits, shortcuts);
        }
    }
}

#[test]
fn a_new_map_is_announced_until_the_restart() {
    let mac = wanted(CUSTOMIZED);
    for keyboard in ["apple", "pc"] {
        let text = windows(keyboard);
        let waits = |active| {
            let found = run(&text, active).diagnostics;
            found.into_iter().find(|d| d.code == "SH6011").map(|d| d.message)
        };
        let says = waits(Some(mac.clone())).expect("left ⌘ still arrives as Ctrl");
        assert_eq!(says.contains("need no Scancode Map"), keyboard == "pc", "{says}");
        assert_eq!(waits(Some(wanted(&text))), None, "{keyboard}");
    }
}

/// VirtualBox's Host key, Windows' language hotkeys and a switched-off lock screen get in the way of Mac
/// shortcuts. Keys that Same Hands leaves alone have no such trouble.
#[test]
fn what_is_in_the_way_of_mac_shortcuts_is_no_trouble_here() {
    let advisory = AdvisoryFacts {
        virtualbox_host_key_rctrl: Some(true),
        input_hotkeys_enabled: true,
        kbm_enabled_with_rows: true,
    };
    let warnings = |text: &str| {
        let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, text)]);
        let facts = HostFacts { active_map: Some(wanted(text)), lock_disabled: true, ..HostFacts::default() };
        let out = compile(&files, &facts, &advisory, 1, false);
        let codes = out.diagnostics.iter().filter(|d| d.severity >= Severity::Warning).map(|d| d.code);
        codes.collect::<Vec<_>>()
    };
    assert_eq!(warnings(CUSTOMIZED), ["SH6010", "SH6012", "SH6014"]);
    for keyboard in ["apple", "pc"] {
        assert!(warnings(&windows(keyboard)).is_empty(), "{keyboard}: {:?}", warnings(&windows(keyboard)));
    }
}

/// "The Windows key" and "Left side only" are about Mac shortcuts.
#[test]
fn choices_made_for_mac_shortcuts_wait_there() {
    let plain = wanted(&windows("apple"));
    for op in [Op::WindowsKey(vec![Key::CapsLock]), Op::WindowsKey(vec![]), Op::Sides(Sides::LeftOnly)] {
        let text = apply(CUSTOMIZED, std::slice::from_ref(&op)).unwrap();
        let there = with(&text, "apple", Convention::Win);
        assert_eq!(wanted(&there), plain, "{op:?}");
        assert!(!run(&there, None).diagnostics.iter().any(|d| d.code == "SH9007"), "{op:?}");
        assert_eq!(with(&there, "apple", Convention::Mac), text, "{op:?}");
    }
}

/// The keys as they are printed, or any other arrangement: `roles.win` in the user's file.
#[test]
fn the_places_can_be_changed_in_the_settings_file() {
    let file = |rows: &str| format!("version = 1\n[profile]\nshortcuts = \"windows\"\n{rows}");
    let as_printed = file(
        "[keyboard.apple.roles.win]\nMetaLeft = \"none\"\nAltLeft = \"none\"\nMetaRight = \"none\"\nAltRight = \"none\"\n",
    );
    assert!(wanted(&as_printed).is_empty());
    let caps = wanted(&file("[keyboard.apple.roles.win]\nCapsLock = \"lctrl\"\n"));
    assert_eq!(caps.produces(Key::CapsLock), Some(Key::ControlLeft));
    assert_eq!(caps.produces(Key::MetaLeft), Some(Key::AltLeft), "the others stay");
    // A Mac role has no meaning there, and the other way round.
    for (table, role) in [("win", "lcmd"), ("win", "ropt"), ("mac", "lalt")] {
        let out = run(&file(&format!("[keyboard.apple.roles.{table}]\nCapsLock = \"{role}\"\n")), None);
        let d = out.diagnostics.iter().find(|d| d.line == 5).unwrap_or_else(|| panic!("{table} {role}"));
        assert_eq!(d.code, "SH2001");
        assert!(d.message.contains(role), "{}", d.message);
    }
}
