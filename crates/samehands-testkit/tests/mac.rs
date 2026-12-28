//! Windows shortcuts on a Mac, key by key. Nobody has tried them on a real one yet: this is what the
//! engine makes of them, and it needs no Mac.

use samehands_core::Os;
use samehands_testkit::{Harness, config_on};

/// With a Windows keyboard, so that every key is called what it is.
fn h() -> Harness {
    let user = "version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"pc\"\n";
    Harness::new(config_on(Os::Macos, user))
}

fn in_app(bundle: &str) -> Harness {
    let mut h = h();
    h.focus_exe("", bundle);
    h
}

fn each(h: &mut Harness, rows: &[(&[&str], &str)]) {
    for (keys, want) in rows {
        assert_eq!(h.chord(keys), [*want], "{keys:?}");
    }
    h.assert_all_up();
}

/// The Ctrl key is ⌘ already when it arrives, so most chords need nothing.
#[test]
fn control_is_command_there() {
    let mut h = h();
    assert_eq!(h.run("v ControlLeft v KeyC ^ KeyC ^ ControlLeft"), "=LWin↓ =C↓ =C↑ =LWin↑");
    each(
        &mut h,
        &[
            (&["ControlLeft", "KeyV"], "Cmd+V"),
            (&["ControlLeft", "ShiftLeft", "KeyT"], "Shift+Cmd+T"),
            (&["ControlLeft", "KeyY"], "Shift+Cmd+Z"),
            (&["ControlLeft", "ShiftLeft", "KeyV"], "Opt+Shift+Cmd+V"),
            (&["ControlRight", "KeyS"], "Cmd+S"),
        ],
    );
}

#[test]
fn text() {
    each(
        &mut h(),
        &[
            (&["Home"], "Cmd+Left"),
            (&["ShiftLeft", "End"], "Shift+Cmd+Right"),
            (&["ControlLeft", "Home"], "Cmd+Up"),
            (&["ControlLeft", "ArrowLeft"], "Opt+Left"),
            (&["ControlLeft", "ShiftLeft", "ArrowRight"], "Opt+Shift+Right"),
            (&["ControlLeft", "Backspace"], "Opt+Backspace"),
            (&["ControlLeft", "Delete"], "Opt+Delete"),
        ],
    );
}

/// The Mac's switcher stays open as long as Alt is down, and never sees ⌥.
#[test]
fn the_app_switcher() {
    let mut h = h();
    assert_eq!(h.run("v AltLeft v Tab ^ Tab"), "=LAlt↓ Mask -LAlt↑ +LWin↓ +Tab↓ -Tab↑");
    assert_eq!(h.run("v Tab ^ Tab"), "+Tab↓ -Tab↑");
    assert_eq!(h.run("^ AltLeft"), "-LWin↑");
    h.assert_all_up();
}

#[test]
fn apps_and_the_system() {
    each(
        &mut h(),
        &[
            (&["AltLeft", "F4"], "Cmd+Q"),
            (&["ControlLeft", "Tab"], "Shift+Cmd+BracketRight"),
            (&["ControlLeft", "ShiftLeft", "Tab"], "Shift+Cmd+BracketLeft"),
            (&["ControlLeft", "Escape"], "Cmd+Space"),
            (&["ControlLeft", "ShiftLeft", "Escape"], "Opt+Cmd+Escape"),
            (&["MetaLeft", "KeyL"], "Ctrl+Cmd+Q"),
            (&["MetaLeft", "KeyS"], "Cmd+Space"),
            (&["MetaLeft", "Period"], "Ctrl+Cmd+Space"),
            (&["MetaLeft", "Tab"], "Ctrl+Up"),
            (&["MetaLeft", "Space"], "Ctrl+Opt+Space"),
            (&["MetaLeft", "ShiftLeft", "KeyS"], "Ctrl+Shift+Cmd+4"),
            (&["ControlLeft", "Space"], "Ctrl+Space"),
            // The key itself is Control, for what only the Mac has.
            (&["MetaLeft", "KeyA"], "Ctrl+A"),
        ],
    );
}

/// The Windows key alone opened Start; here it opens the search.
#[test]
fn the_windows_key_alone() {
    let mut h = h();
    let out = h.run("v MetaLeft ^ MetaLeft");
    assert!(out.ends_with("+LWin↓ +Space↓ -Space↑ -LWin↑"), "{out}");
    h.assert_all_up();
}

/// Tiling is on the Mac's Fn key, which nothing can press yet. ⌃← instead would be another desktop.
#[test]
fn what_the_mac_cannot_do_yet_does_nothing() {
    let mut h = h();
    for key in ["ArrowLeft", "ArrowRight", "ArrowUp"] {
        assert_eq!(h.chord(&["MetaLeft", key]), [""; 0], "{key}");
    }
    h.assert_all_up();
}

/// In a terminal, Ctrl is the shell's.
#[test]
fn terminals() {
    for bundle in ["com.apple.Terminal", "com.googlecode.iterm2"] {
        each(
            &mut in_app(bundle),
            &[
                (&["ControlLeft", "KeyC"], "Ctrl+C"),
                (&["ControlLeft", "KeyR"], "Ctrl+R"),
                (&["ControlLeft", "KeyZ"], "Ctrl+Z"),
                (&["ControlLeft", "ShiftLeft", "KeyC"], "Cmd+C"),
                (&["ControlLeft", "ShiftLeft", "KeyV"], "Cmd+V"),
                (&["ControlLeft", "KeyV"], "Cmd+V"),
                (&["ControlLeft", "ShiftLeft", "KeyT"], "Cmd+T"),
                (&["Home"], "Ctrl+A"),
                (&["End"], "Ctrl+E"),
                (&["AltLeft", "F4"], "Cmd+Q"),
            ],
        );
    }
}

#[test]
fn apps_with_shortcuts_of_their_own() {
    each(
        &mut in_app("com.google.Chrome"),
        &[
            (&["AltLeft", "ArrowLeft"], "Cmd+BracketLeft"),
            (&["ControlLeft", "KeyH"], "Cmd+Y"),
            (&["F12"], "Opt+Cmd+I"),
            (&["F5"], "Cmd+R"),
        ],
    );
    each(
        &mut in_app("com.apple.finder"),
        &[
            (&["AltLeft", "ArrowUp"], "Cmd+Up"),
            (&["Delete"], "Cmd+Backspace"),
            (&["F2"], "Enter"),
            (&["ControlLeft", "KeyL"], "Shift+Cmd+G"),
        ],
    );
    each(
        &mut in_app("com.microsoft.VSCode"),
        &[
            (&["ControlLeft", "Backquote"], "Ctrl+Backquote"),
            (&["ControlLeft", "KeyH"], "Opt+Cmd+F"),
            (&["AltLeft", "ArrowUp"], "Opt+Up"),
            // ⌥↑ would move the line.
            (&["ControlLeft", "ArrowUp"], "Ctrl+PageUp"),
        ],
    );
}

/// ⌃ ⌥ ⌘ of an Apple keyboard are Ctrl, Win and Alt: where a Windows keyboard has them.
#[test]
fn an_apple_keyboard() {
    let mut h = Harness::on(Os::Macos);
    each(
        &mut h,
        &[
            (&["ControlLeft", "KeyC"], "Cmd+C"),
            (&["AltLeft", "KeyL"], "Ctrl+Cmd+Q"),
            (&["MetaLeft", "F4"], "Cmd+Q"),
        ],
    );
}

/// The Mac's own shortcuts are left to the Mac; a Windows keyboard only has its keys in other places.
#[test]
fn mac_shortcuts_on_a_mac() {
    let user = "version = 1\n[profile]\nshortcuts = \"mac\"\nkeyboard = \"pc\"\n";
    let mut h = Harness::new(config_on(Os::Macos, user));
    each(
        &mut h,
        &[
            (&["AltLeft", "KeyC"], "Cmd+C"),
            (&["MetaLeft", "ArrowLeft"], "Opt+Left"),
            (&["ControlLeft", "KeyA"], "Ctrl+A"),
            (&["AltLeft", "Tab"], "Cmd+Tab"),
        ],
    );
    assert!(!h.os.render().contains('+'), "nothing but the keys themselves: {}", h.os.render());
}
