//! Named goldens against the built-in data + starter file, with the
//! default Scancode Map active: Left Cmd arrives as Right Ctrl, Right Cmd is the Windows key.

use samehands_core::{Control, RunMode};
use samehands_testkit::Harness;

fn h() -> Harness {
    Harness::default_map()
}

#[test]
fn cmd_c_is_native() {
    let mut h = h();
    assert_eq!(h.run("v MetaLeft v KeyC ^ KeyC ^ MetaLeft"), "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
    h.assert_all_up();
}

#[test]
fn cmd_c_in_windows_terminal_is_ctrl_insert() {
    let mut h = h();
    h.focus_exe("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS");
    let out = h.run("v MetaLeft v KeyC ^ KeyC ^ MetaLeft");
    assert_eq!(out, "=RCtrl↓ +Insert↓ -Insert↑ =RCtrl↑");
    h.assert_all_up();
}

#[test]
fn cmd_left_is_home_with_suppress_restore() {
    let mut h = h();
    let out = h.run("v MetaLeft v ArrowLeft ^ ArrowLeft ^ MetaLeft");
    assert_eq!(out, "=RCtrl↓ -RCtrl↑ +Home↓ -Home↑ +RCtrl↓ Mask =RCtrl↑");
    h.assert_all_up();
    h.assert_engine_model_matches();
}

#[test]
fn opt_left_is_ctrl_left_and_option_never_reaches_windows() {
    let mut h = Harness::option_held_back();
    let out = h.run("v AltLeft v ArrowLeft ^ ArrowLeft ^ AltLeft");
    assert_eq!(out, "+LCtrl↓ +Left↓ -Left↑ -LCtrl↑");
    h.assert_all_up();
}

#[test]
fn opt_shift_right_selects_word() {
    let mut h = Harness::option_held_back();
    let out = h.run("v AltLeft v ShiftLeft v ArrowRight ^ ArrowRight ^ ShiftLeft ^ AltLeft");
    assert_eq!(out, "=LShift↓ +LCtrl↓ +Right↓ -Right↑ -LCtrl↑ =LShift↑");
    h.assert_all_up();
}

#[test]
fn unbound_option_chord_materializes_alt() {
    let mut h = Harness::option_held_back();
    let out = h.run("v AltLeft v KeyF ^ KeyF ^ AltLeft");
    assert_eq!(out, "+LAlt↓ =F↓ =F↑ =LAlt↑");
    h.assert_all_up();
}

#[test]
fn lone_option_tap_emits_nothing() {
    let mut h = Harness::option_held_back();
    assert_eq!(h.run("v AltLeft ^ AltLeft"), "");
    assert_eq!(h.run("v AltRight ^ AltRight"), "");
    h.assert_all_up();
}

/// As on any keyboard: a dictation or push-to-talk key works, and Option+click.
#[test]
fn option_alone_reaches_windows() {
    let mut h = h();
    assert_eq!(h.run("v AltRight ^ AltRight"), "=RAlt↓ =RAlt↑");
    assert_eq!(h.run("v AltLeft v KeyF ^ KeyF ^ AltLeft"), "=LAlt↓ =F↓ =F↑ =LAlt↑");
    h.assert_all_up();
}

/// Alt is let go for the arrow, and the masks keep it from opening a menu.
#[test]
fn option_shortcuts_open_no_menu() {
    let mut h = h();
    let out = h.run("v AltLeft v ArrowLeft ^ ArrowLeft ^ AltLeft");
    assert_eq!(out, "=LAlt↓ Mask -LAlt↑ +LCtrl↓ +Left↓ -Left↑ -LCtrl↑ +LAlt↓ Mask =LAlt↑");
    h.assert_all_up();
    h.assert_engine_model_matches();
}

#[test]
fn cmd_tab_session() {
    let mut h = h();
    let out = h.run("v MetaLeft v Tab ^ Tab v Tab ^ Tab ^ MetaLeft");
    assert_eq!(out, "=RCtrl↓ -RCtrl↑ +LAlt↓ +Tab↓ -Tab↑ +Tab↓ -Tab↑ -LAlt↑");
    h.assert_all_up();
    // Shift reverses natively; Esc cancels and ends the session.
    let out =
        h.run("v MetaLeft v Tab ^ Tab v ShiftLeft v Tab ^ Tab ^ ShiftLeft v Escape ^ Escape ^ MetaLeft");
    assert!(out.starts_with("=RCtrl↓ -RCtrl↑ +LAlt↓ +Tab↓ -Tab↑ =LShift↓ +Tab↓ -Tab↑"), "{out}");
    assert!(out.contains("+Escape↓ -Escape↑ -LAlt↑"), "{out}");
    // Never Ctrl+Alt+Tab: Right Ctrl is released before Alt goes down and stays up until Alt is up.
    let alt_down = out.find("+LAlt↓").unwrap();
    let alt_up = out.find("-LAlt↑").unwrap();
    assert!(!out[alt_down..alt_up].contains("RCtrl↓"), "{out}");
    h.assert_all_up();
}

#[test]
fn cmd_tab_then_q_or_h_never_acts_on_the_window_in_front() {
    // Q and H inside the switcher never end the session to run quit_app or hide_app on whatever
    // window is in front before the switch completes.
    let mut h = h();
    // Q does nothing (no Delete into the switcher: Windows would close the highlighted window
    // itself, past the console and File Explorer guards of quit_app), repeats included.
    let out = h.run("v MetaLeft v Tab ^ Tab v KeyQ r KeyQ r KeyQ ^ KeyQ");
    assert_eq!(out, "=RCtrl↓ -RCtrl↑ +LAlt↓ +Tab↓ -Tab↑", "{out}");
    // Still in the session: Tab moves on, and releasing Cmd ends it normally (Alt up).
    assert_eq!(h.run("v Tab ^ Tab ^ MetaLeft"), "+Tab↓ -Tab↑ -LAlt↑");
    h.assert_all_up();
    // H does nothing (Windows has no hide) and the switcher stays open: its repeats and its
    // release are swallowed too, and Tab still moves on.
    let out = h.run("v MetaLeft v Tab ^ Tab v KeyH r KeyH ^ KeyH");
    assert_eq!(out, "=RCtrl↓ -RCtrl↑ +LAlt↓ +Tab↓ -Tab↑", "{out}");
    assert_eq!(h.run("v Tab ^ Tab ^ MetaLeft"), "+Tab↓ -Tab↑ -LAlt↑");
    assert!(!h.os.render().contains("Call("), "{}", h.os.render());
    h.assert_all_up();
    h.assert_engine_model_matches();
}

#[test]
fn cmd_space_session_and_then_c_never_becomes_win_c() {
    let mut h = h();
    let out = h.run("v MetaLeft v Space ^ Space v Space ^ Space ^ MetaLeft");
    assert_eq!(out, "=RCtrl↓ -RCtrl↑ +LWin↓ +Space↓ -Space↑ +Space↓ -Space↑ -LWin↑");
    h.assert_all_up();
    let out = h.run("v MetaLeft v Space ^ Space v KeyC ^ KeyC ^ MetaLeft");
    // The session ends first (Win up), Cmd's Right Ctrl is restored, then C passes: Ctrl+C.
    assert_eq!(out, "=RCtrl↓ -RCtrl↑ +LWin↓ +Space↓ -Space↑ -LWin↑ +RCtrl↓ =C↓ =C↑ =RCtrl↑");
    h.assert_all_up();
}

#[test]
fn shift_cmd_space_goes_backward() {
    let mut h = h();
    let out = h.run("v ShiftLeft v MetaLeft v Space ^ Space ^ MetaLeft ^ ShiftLeft");
    assert!(out.starts_with("=LShift↓ =RCtrl↓"), "{out}");
    assert!(out.contains("+LWin↓ +Space↓ -Space↑ -LWin↑"), "{out}");
    h.assert_all_up();
}

#[test]
fn ctrl_cmd_q_locks_after_release() {
    let mut h = h();
    let out = h.run("v ControlLeft v MetaLeft v KeyQ ^ KeyQ ^ MetaLeft ^ ControlLeft");
    assert_eq!(out, "=LCtrl↓ =RCtrl↓ =RCtrl↑ =LCtrl↑ Call(Lock)");
    h.assert_all_up();
}

#[test]
fn right_cmd_is_the_windows_key() {
    let mut h = Harness::option_held_back();
    assert_eq!(h.run("v MetaRight ^ MetaRight"), "=RWin↓ =RWin↑");
    assert_eq!(h.run("v MetaRight v KeyE ^ KeyE ^ MetaRight"), "=RWin↓ =E↓ =E↑ =RWin↑");
    // Right Cmd + Option + D = Win+Alt+D (passthrough materializes Alt).
    let out = h.run("v MetaRight v AltLeft v KeyD ^ KeyD ^ AltLeft ^ MetaRight");
    assert_eq!(out, "=RWin↓ +LAlt↓ =D↓ =D↑ =LAlt↑ =RWin↑");
    h.assert_all_up();
}

#[test]
fn screenshot_region_is_win_shift_s() {
    let mut h = h();
    let out = h.run("v ShiftLeft v MetaLeft v Digit4 ^ Digit4 ^ MetaLeft ^ ShiftLeft");
    assert!(out.contains("+LWin↓ +S↓ -S↑ -LWin↑"), "{out}");
    assert!(!out.contains("+LCtrl"), "{out}");
    h.assert_all_up();
}

#[test]
fn terminal_rules() {
    let mut h = h();
    h.focus_exe("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS");
    // F1t: an unlisted Cmd chord is swallowed (never XOFF).
    assert_eq!(h.run("v MetaLeft v KeyS ^ KeyS ^ MetaLeft"), "=RCtrl↓ =RCtrl↑");
    // Physical Control stays literal: Ctrl+C = SIGINT.
    assert_eq!(h.run("v ControlLeft v KeyC ^ KeyC ^ ControlLeft"), "=LCtrl↓ =C↓ =C↑ =LCtrl↑");
    // Cmd+Z is blocked in terminals (WSL Ctrl+Z = suspend).
    assert_eq!(h.run("v MetaLeft v KeyZ ^ KeyZ ^ MetaLeft"), "=RCtrl↓ =RCtrl↑");
    // Cmd+V -> Ctrl+Shift+V in Windows Terminal.
    let out = h.run("v MetaLeft v KeyV ^ KeyV ^ MetaLeft");
    assert_eq!(out, "=RCtrl↓ +LShift↓ +V↓ -V↑ -LShift↑ =RCtrl↑");
    h.assert_all_up();
}

#[test]
fn explorer_safety_rows() {
    let mut h = h();
    h.focus_exe("explorer.exe", "CabinetWClass");
    assert_eq!(h.run("v MetaLeft v KeyD ^ KeyD ^ MetaLeft"), "=RCtrl↓ =RCtrl↑");
    let out = h.run("v MetaLeft v ArrowUp ^ ArrowUp ^ MetaLeft");
    assert!(out.contains("+LAlt↓ +Up↓ -Up↑ -LAlt↑"), "{out}");
    h.assert_all_up();
}

#[test]
fn the_starters_extras() {
    let mut h = h();
    let opt_cmd = |k: &str| format!("v AltLeft v MetaLeft v {k} ^ {k} ^ MetaLeft ^ AltLeft");
    // Paste without formatting, on the short chord and on the Mac's own.
    let short = h.run("v ShiftLeft v MetaLeft v KeyV ^ KeyV ^ MetaLeft ^ ShiftLeft");
    let mac = h.run("v AltLeft v ShiftLeft v MetaLeft v KeyV ^ KeyV ^ MetaLeft ^ ShiftLeft ^ AltLeft");
    for out in [short, mac] {
        assert!(out.contains("V↓"), "{out}");
    }
    assert!(h.run(&opt_cmd("KeyV")).contains("+LWin↓ +V↓ -V↑"));
    // Half the screen, also in browsers, where these keys would switch tabs.
    h.focus_exe("chrome.exe", "Chrome_WidgetWin_1");
    assert!(h.run(&opt_cmd("ArrowLeft")).contains("+LWin↓ +Left↓ -Left↑ -LWin↑"));
    assert!(h.run(&opt_cmd("ArrowRight")).contains("+LWin↓ +Right↓ -Right↑ -LWin↑"));
    h.assert_all_up();
}

#[test]
fn a_key_can_become_another_key() {
    let user = "version = 1\n[bind]\n\"f17\" = \"media.volume_down\"\n\"f19\" = \"system.sleep\"\n";
    let mut h = Harness::new(samehands_testkit::config(Some(user), true));
    // Volume down while F17 is held; sleep only after F19 is released.
    assert_eq!(h.run("v F17 ^ F17"), "+AudioVolumeDown↓ -AudioVolumeDown↑");
    assert_eq!(h.run("v F19"), "");
    assert_eq!(h.run("^ F19"), "+Sleep↓ -Sleep↑");
}

#[test]
fn keypad_clear_keeps_num_lock() {
    let mut h = h();
    assert_eq!(h.run("v NumLock ^ NumLock"), "Call(EnsureNumLock)");
}

/// Windows reports the right Shift in a way of its own; a shortcut does not care which Shift it is.
#[test]
fn either_shift_makes_the_same_shortcut() {
    for key in ["Digit3", "Digit4", "KeyV", "KeyZ", "KeyT", "Tab", "ArrowLeft", "ArrowUp", "BracketLeft"] {
        let press = |shift: &str| {
            let mut h = h();
            let out = h.run(&format!("v {shift} v MetaLeft v {key} ^ {key} ^ MetaLeft ^ {shift}"));
            h.assert_all_up();
            h.assert_engine_model_matches();
            // Which of two keys goes up first in the same moment does not matter.
            let out = out.replace("RShift", "LShift");
            let mut keys: Vec<&str> = out.split(' ').collect();
            for together in keys.chunk_by_mut(|a, b| a.starts_with('-') && b.starts_with('-')) {
                together.sort_unstable();
            }
            keys.join(" ")
        };
        assert_eq!(press("ShiftRight"), press("ShiftLeft"), "{key}");
    }
}

#[test]
fn panic_chord_resets_and_second_press_pauses() {
    let mut h = h();
    // Something held: Cmd + session.
    h.run("v MetaLeft v Tab ^ Tab");
    let out = h.run("v ShiftLeft v ShiftRight v Escape");
    assert!(out.contains("Mask"), "{out}");
    h.assert_all_up();
    // Every physically held key is stale now: their ups are swallowed.
    assert_eq!(h.run("^ Escape ^ ShiftRight ^ ShiftLeft ^ MetaLeft"), "");
    h.assert_all_up();
    // Second press within 3 s toggles pause.
    h.run("v ShiftLeft v ShiftRight v Escape ^ Escape ^ ShiftRight ^ ShiftLeft");
    h.run("v ShiftLeft v ShiftRight v Escape ^ Escape ^ ShiftRight ^ ShiftLeft");
    assert!(matches!(h.engine.run_mode(), RunMode::Paused(_)));
    // Paused: output = input.
    assert_eq!(h.run("v MetaLeft v ArrowLeft ^ ArrowLeft ^ MetaLeft"), "=RCtrl↓ =Left↓ =Left↑ =RCtrl↑");
    h.assert_all_up();
}

#[test]
fn pause_releases_everything() {
    let mut h = h();
    h.run("v MetaLeft v Space ^ Space"); // Win held by the session
    h.control(Control::SetRunMode(RunMode::Paused(1)));
    h.assert_all_up();
    assert_eq!(h.run("^ MetaLeft"), "");
}

#[test]
fn without_the_map_everything_passes() {
    let mut h = Harness::new(samehands_testkit::config(None, false));
    assert!(matches!(h.engine.run_mode(), RunMode::Paused(_)));
    assert_eq!(h.run("v MetaLeft v KeyC ^ KeyC ^ MetaLeft"), "=LWin↓ =C↓ =C↑ =LWin↑");
    assert_eq!(h.run("v AltLeft v ArrowLeft ^ ArrowLeft ^ AltLeft"), "=LAlt↓ =Left↓ =Left↑ =LAlt↑");
}

#[test]
fn demotion_when_the_map_is_not_loaded() {
    // The config believes the map is active, but hardware still sends E0 5B (Left Win).
    let mut h = h();
    h.hook(samehands_core::Key::MetaLeft, false, 0, 0);
    h.hook(samehands_core::Key::KeyC, false, 0, 0);
    h.hook(samehands_core::Key::KeyC, true, 0, 0);
    h.hook(samehands_core::Key::MetaLeft, true, 0, 0);
    assert_eq!(h.os.render(), "=C↓ =C↑");
    assert!(h.engine.is_demoted());
    // The next press is plain Windows input.
    h.hook(samehands_core::Key::MetaLeft, false, 0, 0);
    h.hook(samehands_core::Key::MetaLeft, true, 0, 0);
    assert!(h.os.render().ends_with("=LWin↓ =LWin↑"));
    h.assert_all_up();
}

#[test]
fn autorepeat_replays_bound_chords() {
    let mut h = Harness::option_held_back();
    let out = h.run("v AltLeft v Backspace r Backspace ^ Backspace ^ AltLeft");
    assert_eq!(out, "+LCtrl↓ +Backspace↓ -Backspace↑ -LCtrl↑ +LCtrl↓ +Backspace↓ -Backspace↑ -LCtrl↑");
    h.assert_all_up();
}

#[test]
fn text_macro_never_inherits_held_modifiers() {
    let user = r#"
version = 1
[bind]
"ctrl+opt+cmd+m" = { text = "Best regards,\nAlex" }
[keyboard.apple.policy]
option = "lazy"
"#;
    let mut h = Harness::new(samehands_testkit::config(Some(user), true));
    let out = h.run("v ControlLeft v AltLeft v MetaLeft v KeyM ^ KeyM ^ MetaLeft ^ AltLeft ^ ControlLeft");
    // Control and Cmd (Right Ctrl) are released before typing, Enter is a bare tap, then restored.
    assert!(out.starts_with("=LCtrl↓ =RCtrl↓ -LCtrl↑ -RCtrl↑ U↓ U↑"), "{out}");
    assert!(out.contains("+Enter↓ -Enter↑"), "{out}");
    assert!(!out.contains("Ctrl↓ +Enter"), "{out}");
    h.assert_all_up();
}

#[test]
fn user_win_binding_masks_start() {
    let user = r#"
version = 1
[bind]
"win+m" = "window.minimize"
"#;
    let mut h = Harness::new(samehands_testkit::config(Some(user), true));
    let out = h.run("v MetaRight v KeyM ^ KeyM ^ MetaRight");
    assert_eq!(out, "=RWin↓ Call(Syscommand(Minimize)) Mask =RWin↑");
    h.assert_all_up();
}

#[test]
fn config_swap_mid_chord_keeps_release_ops() {
    let mut h = h();
    h.run("v F17");
    let cfg = samehands_testkit::config(Some("version = 1\n"), true);
    h.set_config(cfg);
    h.run("^ F17");
    h.assert_all_up();
}

#[test]
fn focus_change_releases_materialized_alt() {
    let mut h = Harness::option_held_back();
    h.run("v AltLeft v KeyF ^ KeyF");
    h.focus_exe("notepad.exe", "Notepad");
    h.assert_all_up();
    assert_eq!(h.run("^ AltLeft"), "");
}
