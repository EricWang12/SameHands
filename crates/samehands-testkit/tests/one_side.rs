//! "Left side only": right ⌘, ⌥ and ⌃ are the computer's own keys. Right ⌃ arrives under a spare scan,
//! because left ⌘ is Right Ctrl to Windows, and the engine presses the real one for it.

use samehands_core::{Control, Key, RunMode};
use samehands_testkit::*;

const LEFT_ONLY: &str = "version = 1\n[keyboard.apple.roles.mac]\nMetaRight = \"none\"\nAltRight = \"none\"\nControlRight = \"none\"\n";

fn h() -> Harness {
    Harness::new(config(Some(LEFT_ONLY), true))
}

#[track_caller]
fn stream(keys: &str, sees: &str) {
    let mut h = h();
    assert_eq!(h.run(keys), sees, "{keys}");
    h.assert_all_up();
    h.assert_engine_model_matches();
}

#[test]
fn the_right_keys_are_plain_windows_keys() {
    stream("v AltRight ^ AltRight", "=RAlt↓ =RAlt↑");
    stream("v AltRight v ArrowLeft ^ ArrowLeft ^ AltRight", "=RAlt↓ =Left↓ =Left↑ =RAlt↑");
    stream("v MetaRight v KeyE ^ KeyE ^ MetaRight", "=RWin↓ =E↓ =E↑ =RWin↑");
    // ⌃A is "line start" and ⌘← too; with the right Control key they are Windows' own.
    stream("v ControlRight v KeyA ^ KeyA ^ ControlRight", "+RCtrl↓ =A↓ =A↑ -RCtrl↑");
    stream("v ControlRight v ArrowLeft ^ ArrowLeft ^ ControlRight", "+RCtrl↓ =Left↓ =Left↑ -RCtrl↑");
    stream("v ControlRight r ControlRight ^ ControlRight", "+RCtrl↓ -RCtrl↑");
}

#[test]
fn the_left_keys_keep_their_mac_shortcuts() {
    let mut both = Harness::new(config(Some("version = 1\n"), true));
    for keys in [
        "v MetaLeft v KeyC ^ KeyC ^ MetaLeft",
        "v MetaLeft v ArrowLeft ^ ArrowLeft ^ MetaLeft",
        "v AltLeft v ArrowLeft ^ ArrowLeft ^ AltLeft",
        "v ControlLeft v KeyA ^ KeyA ^ ControlLeft",
    ] {
        stream(keys, &both.run(keys));
    }
}

#[test]
fn left_command_and_right_control_share_a_key_without_letting_go_early() {
    for keys in [
        "v MetaLeft v ControlRight ^ ControlRight v KeyC ^ KeyC ^ MetaLeft",
        "v ControlRight v MetaLeft ^ ControlRight v KeyC ^ KeyC ^ MetaLeft",
    ] {
        let mut h = h();
        let out = h.run(keys);
        let (before, _) = out.split_once("=C↓").unwrap();
        assert!(!before.contains("RCtrl↑"), "⌘ is still held: {out}");
        h.assert_all_up();
    }
    // ⌘ let go by the engine for a Win shortcut, then right Control, then everything up.
    let mut h = h();
    h.run("v MetaLeft v ShiftLeft v Digit4 ^ Digit4 ^ ShiftLeft v ControlRight ^ ControlRight ^ MetaLeft");
    h.assert_all_up();
    assert_eq!(h.run("v MetaLeft v KeyC ^ KeyC ^ MetaLeft"), "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
}

#[test]
fn right_control_works_while_paused_and_survives_a_reset() {
    let mut h = h();
    h.control(Control::SetRunMode(RunMode::Paused(1)));
    assert_eq!(h.run("v ControlRight v KeyC ^ KeyC ^ ControlRight"), "+RCtrl↓ =C↓ =C↑ -RCtrl↑");
    h.control(Control::SetRunMode(RunMode::Active));
    h.run("v ControlRight");
    h.control(Control::HardRelease);
    h.assert_all_up();
    h.run("^ ControlRight");
    h.assert_all_up();
}

#[test]
fn before_the_restart_right_control_stays_what_it_was() {
    let map = config_map("version = 1\n");
    let mut h = Harness::new(config_with_map(Some(LEFT_ONLY), Some(map)));
    assert_eq!(h.cfg.below_hook.os_key(Key::ControlRight), Key::ControlRight);
    assert_eq!(h.run("v ControlRight v KeyC ^ KeyC ^ ControlRight"), "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
    // The other two change at once.
    assert_eq!(h.run("v AltRight v ArrowLeft ^ ArrowLeft ^ AltRight"), "=RAlt↓ =Left↓ =Left↑ =RAlt↑");
    h.assert_all_up();
}
