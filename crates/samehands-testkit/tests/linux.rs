//! Mac shortcuts on Linux, key by key. The program moves the keys itself there, and the desktop has
//! panels and switchers of its own; the rest is the same engine with the same rules.

use samehands_core::Os;
use samehands_testkit::Harness;

fn h() -> Harness {
    Harness::on(Os::Linux)
}

fn in_app(class: &str) -> Harness {
    let mut h = h();
    h.focus_exe("", class);
    h
}

/// The command key is Ctrl already when it arrives, so most chords need nothing.
#[test]
fn command_is_control_there() {
    let mut h = h();
    assert_eq!(h.run("v MetaLeft v KeyC ^ KeyC ^ MetaLeft"), "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
    assert_eq!(h.chord(&["MetaLeft", "ShiftLeft", "KeyZ"]), ["Ctrl+Shift+Z"]);
    assert_eq!(h.chord(&["MetaLeft", "ArrowLeft"]), ["Home"]);
    assert_eq!(h.chord(&["MetaLeft", "ShiftLeft", "Digit4"]), ["PrintScreen"]);
    assert_eq!(h.chord(&["ControlLeft", "MetaLeft", "KeyF"]), ["Call(Syscommand(FullscreenToggle))"]);
    h.assert_all_up();
}

/// The right command key is the Super key, for the desktop's own shortcuts: the left one, for only
/// that opens the overview of every GNOME.
#[test]
fn the_right_command_key_is_super() {
    let mut h = h();
    assert_eq!(h.run("v MetaRight ^ MetaRight"), "=LWin↓ =LWin↑");
    assert_eq!(h.chord(&["MetaRight", "KeyL"]), ["Super+L"]);
}

/// The switcher stays open as long as Command is down, and never sees Ctrl.
#[test]
fn the_app_switcher() {
    let mut h = h();
    assert_eq!(h.run("v MetaLeft v Tab ^ Tab"), "=RCtrl↓ -RCtrl↑ +LWin↓ +Tab↓ -Tab↑");
    assert_eq!(h.run("v Tab ^ Tab"), "+Tab↓ -Tab↑");
    assert_eq!(h.run("v KeyQ ^ KeyQ"), "=Q↓ =Q↑", "quits the highlighted app, as on a Mac");
    assert_eq!(h.run("^ MetaLeft"), "-LWin↑");
    h.assert_all_up();
}

#[test]
fn the_windows_of_an_app() {
    let mut h = h();
    let out = h.run("v MetaLeft v Backquote ^ Backquote v Backquote ^ Backquote ^ MetaLeft");
    assert_eq!(out, "=RCtrl↓ -RCtrl↑ +LWin↓ +Backquote↓ -Backquote↑ +Backquote↓ -Backquote↑ -LWin↑");
    h.assert_all_up();
}

/// GNOME opens the overview when Super goes down and up again with no other key in between, and closes
/// it again for the next one: nothing may follow.
#[test]
fn the_overview_is_a_tap_of_super_alone() {
    for keys in ["v MetaLeft v Space ^ Space ^ MetaLeft", "v MetaLeft v Space ^ MetaLeft ^ Space"] {
        let mut h = h();
        assert_eq!(h.run(keys), "=RCtrl↓ -RCtrl↑ +LWin↓ -LWin↑", "{keys}");
        h.assert_all_up();
    }
    let mut h = h();
    let out = h.run("v ControlLeft v ArrowUp ^ ArrowUp ^ ControlLeft");
    assert_eq!(out, "=LCtrl↓ -LCtrl↑ +LWin↓ -LWin↑");
    // Held down, it must not open and close.
    let out = h.run("v MetaLeft v Space r Space r Space ^ Space ^ MetaLeft");
    assert_eq!(out.matches("+LWin↓").count(), 1, "{out}");
    h.assert_all_up();
}

/// A panel that has just opened takes the next keys.
#[test]
fn nothing_follows_a_shortcut_with_super() {
    let mut h = h();
    let out = h.run("v ControlLeft v MetaLeft v Space ^ Space ^ MetaLeft ^ ControlLeft");
    assert!(out.ends_with("+LWin↓ +Period↓ -Period↑ -LWin↑"), "{out}");
    h.assert_all_up();
}

/// What the terminal gets, app by app. Control is the program's own there.
#[test]
fn terminals() {
    for (class, copy) in [
        ("org.gnome.terminal", "Ctrl+Insert"),
        ("gnome-terminal", "Ctrl+Insert"),
        ("org.gnome.ptyxis", "Ctrl+Insert"),
        ("org.kde.konsole", "Ctrl+Shift+C"),
        ("kitty", "Ctrl+Shift+C"),
    ] {
        let mut h = in_app(class);
        assert_eq!(h.chord(&["MetaLeft", "KeyC"]), [copy], "{class}");
        assert_eq!(h.chord(&["MetaLeft", "KeyV"]), ["Ctrl+Shift+V"], "{class}");
        assert_eq!(h.chord(&["ControlLeft", "KeyC"]), ["Ctrl+C"], "{class}");
        assert_eq!(h.chord(&["ControlLeft", "KeyB"]), ["Ctrl+B"], "{class}");
        assert_eq!(h.chord(&["ControlRight", "KeyC"]), ["Ctrl+C"], "{class}");
        for key in ["KeyZ", "KeyD", "KeyB", "KeyR", "Backslash"] {
            assert_eq!(h.chord(&["MetaLeft", key]), [""; 0], "{class}: Command and {key} type nothing");
        }
        h.assert_all_up();
    }
}

/// The command key arrives as Right Ctrl, but the two are told apart: a right Control key is what it
/// says, or Control like the left one if the user wants that.
#[test]
fn the_right_control_key() {
    let mut h = h();
    assert_eq!(h.chord(&["ControlRight", "KeyA"]), ["Ctrl+A"]);
    assert_eq!(h.chord(&["ControlRight", "MetaLeft", "KeyC"]), ["Ctrl+C"]);
    h.assert_all_up();
    let user = "version = 1\n[keyboard.apple.roles.mac]\nControlRight = \"rctrl\"\n";
    let mut h = Harness::new(samehands_testkit::config_on(Os::Linux, user));
    for control in ["ControlRight", "ControlLeft"] {
        assert_eq!(h.chord(&[control, "KeyA"]), ["Home"], "{control}");
        assert_eq!(h.chord(&[control, "MetaLeft", "KeyF"]), ["Call(Syscommand(FullscreenToggle))"]);
    }
    assert_eq!(h.chord(&["MetaLeft", "KeyC"]), ["Ctrl+C"]);
    h.assert_all_up();
}

/// With Windows shortcuts there is nothing to do, whatever the keyboard.
#[test]
fn windows_shortcuts_on_linux() {
    let user = "version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"pc\"\n";
    let mut h = Harness::new(samehands_testkit::config_on(Os::Linux, user));
    for (keys, want) in [
        (&["ControlLeft", "KeyC"][..], "Ctrl+C"),
        (&["MetaLeft", "KeyE"], "Super+E"),
        (&["AltLeft", "Tab"], "Alt+Tab"),
        (&["ControlLeft", "ArrowLeft"], "Ctrl+Left"),
    ] {
        assert_eq!(h.chord(keys), [want]);
    }
    assert!(!h.os.render().contains('+'), "nothing but the keys themselves: {}", h.os.render());
}

/// The icons on Ubuntu's desktop are a window of a program called `gjs`.
#[test]
fn the_desktop_itself_is_not_quit() {
    assert_eq!(in_app("org.gnome.texteditor").chord(&["MetaLeft", "KeyQ"]), ["Call(App(Quit))"]);
    assert_eq!(in_app("gjs").chord(&["MetaLeft", "KeyQ"]), [""; 0]);
}
