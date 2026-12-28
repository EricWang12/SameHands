//! Terminals (profile §16.2): what a program in a terminal gets for ⌘ and for ⌃, in every terminal
//! the built-in data knows, whether it is an app of its own or a part of an editor.

use samehands_config::builtin::STARTER;
use samehands_config::edit::{Op, apply};
use samehands_config::shortcuts::library;
use samehands_config::terminals::Front;
use samehands_core::Os;
use samehands_testkit::{Harness, config};

/// Program file, window class, class of the control with the keyboard.
type Terminal = (&'static str, &'static str, &'static str);

const XTERM: &str = "xterm-helper-textarea";

const APPS: &[Terminal] = &[
    ("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS", ""),
    ("cmd.exe", "ConsoleWindowClass", ""),
    ("powershell.exe", "ConsoleWindowClass", ""),
    ("mintty.exe", "mintty", ""),
    ("putty.exe", "PuTTY", ""),
    ("kitty.exe", "KiTTY", ""),
    ("wezterm-gui.exe", "org.wezfurlong.wezterm", ""),
    ("alacritty.exe", "Window Class", ""),
    ("Tabby.exe", "Chrome_WidgetWin_1", XTERM),
    ("Hyper.exe", "Chrome_WidgetWin_1", XTERM),
    ("warp.exe", "Window Class", ""),
];
const CURSOR: Terminal = ("Cursor.exe", "Chrome_WidgetWin_1", XTERM);
const VSCODE: Terminal = ("Code.exe", "Chrome_WidgetWin_1", XTERM);
const ORCA: Terminal = ("Orca.exe", "Chrome_WidgetWin_1", XTERM);
const CLAUDE: Terminal = ("Claude.exe", "Chrome_WidgetWin_1", XTERM);
const CHATGPT: Terminal = ("ChatGPT.exe", "Chrome_WidgetWin_1", XTERM);
const INSIDE_APPS: &[Terminal] = &[CURSOR, VSCODE, ORCA, CLAUDE, CHATGPT];

fn all() -> impl Iterator<Item = Terminal> {
    APPS.iter().chain(INSIDE_APPS).copied()
}

fn in_terminal((exe, class, control): Terminal) -> Harness {
    let mut h = Harness::default_map();
    h.focus_control(exe, class, control);
    h
}

/// Ctrl chords the app acts on before the program in its terminal sees them. Cursor: measured in
/// 3.27; VS Code: its list of commands that skip the shell; Orca: the default key table of 1.4.
fn taken_by_the_app(t: Terminal, chord: &str) -> bool {
    let keys = match t.0 {
        "Cursor.exe" => "Minus F J K L N P 2 3 4 5 6 7 8 F3",
        "Code.exe" => "Minus F J K P 2 3 4 5 6 7 8 F3",
        "Orca.exe" => "Minus E F K L N P T W BracketLeft BracketRight 2 3 4 5 6 7 8",
        "WindowsTerminal.exe" => "Minus Tab",
        "putty.exe" | "kitty.exe" => "",
        // Smaller text. (A console window ignores it: Windows has no character for Ctrl+Minus.)
        _ => "Minus",
    };
    // Shift+F3 is "find the previous one".
    let key = chord.strip_prefix("Ctrl+").or(chord.strip_prefix("Shift+")).unwrap_or(chord);
    keys.split(' ').any(|x| x == key)
}

/// What a terminal hands to the program in it, if the app does not take it: a control character for
/// Ctrl with a letter or a key around them (with Shift as well some still are one), and F3, which
/// repeats the last command in a Command Prompt and searches in htop.
fn is_typed(chord: &str) -> bool {
    if ["F3", "Shift+F3"].contains(&chord) {
        return true;
    }
    const PLAIN: &[&str] = &[
        "2",
        "3",
        "4",
        "5",
        "6",
        "7",
        "8",
        "BracketLeft",
        "BracketRight",
        "Backslash",
        "Slash",
        "Minus",
        "Space",
        "Backspace",
        "Enter",
        "Tab",
    ];
    if let Some(k) = chord.strip_prefix("Ctrl+Shift+") {
        return ["2", "6", "Minus", "Backspace"].contains(&k);
    }
    chord.strip_prefix("Ctrl+").is_some_and(|k| (k.len() == 1 && k >= "A") || PLAIN.contains(&k))
}

const KEYS: &str = "KeyA KeyB KeyC KeyD KeyE KeyF KeyG KeyH KeyI KeyJ KeyK KeyL KeyM KeyN KeyO KeyP KeyQ KeyR KeyS \
     KeyT KeyU KeyV KeyW KeyX KeyY KeyZ Digit0 Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 \
     Minus Equal BracketLeft BracketRight Backslash Semicolon Quote Comma Period Slash Enter Backspace Delete \
     ArrowLeft ArrowRight ArrowUp ArrowDown Home End PageUp PageDown F3";

#[test]
fn no_command_key_reaches_the_program_in_a_terminal() {
    let mut wrong = Vec::new();
    for t in all() {
        let mut h = in_terminal(t);
        for held in [&["MetaLeft"][..], &["ShiftLeft", "MetaLeft"], &["AltLeft", "MetaLeft"]] {
            for key in KEYS.split_whitespace() {
                let got = h.chord(&[held, &[key]].concat());
                // Deleting to the start of the line is Ctrl+U on the Mac, too.
                let meant = (held, key) == (&["MetaLeft"], "Backspace") && got == ["Ctrl+U"];
                for c in got.iter().filter(|c| is_typed(c) && !meant && !taken_by_the_app(t, c)) {
                    wrong.push(format!("{}: {}+{key} arrives as {c}", t.0, held.join("+")));
                }
            }
        }
        h.assert_all_up();
    }
    assert!(wrong.is_empty(), "{} chords:\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn copy_and_paste_use_the_terminals_own_keys() {
    for t in all() {
        let (copy, paste) = match t.0 {
            "WindowsTerminal.exe" => ("Ctrl+Insert", "Ctrl+Shift+V"),
            "wezterm-gui.exe" | "alacritty.exe" | "Tabby.exe" | "Hyper.exe" | "warp.exe" | "Orca.exe" => {
                ("Ctrl+Shift+C", "Ctrl+Shift+V")
            }
            _ => ("Ctrl+Insert", "Shift+Insert"),
        };
        let mut h = in_terminal(t);
        assert_eq!(h.chord(&["MetaLeft", "KeyC"]), [copy], "{t:?}");
        assert_eq!(h.chord(&["MetaLeft", "KeyV"]), [paste], "{t:?}");
        assert_eq!(h.chord(&["AltLeft", "ShiftLeft", "MetaLeft", "KeyV"]), [paste], "{t:?}");
        h.assert_all_up();
    }
}

/// Elsewhere there is no key for it, and Ctrl+A would go to the start of the line.
#[test]
fn command_a_selects_the_text_where_the_terminal_has_a_key_for_it() {
    for t in all() {
        let want = match t.0 {
            "WindowsTerminal.exe" | "Orca.exe" | "Tabby.exe" | "Hyper.exe" => "Ctrl+Shift+A",
            _ => "",
        };
        assert_eq!(in_terminal(t).chord(&["MetaLeft", "KeyA"]).join(" "), want, "{t:?}");
    }
}

#[test]
fn control_keys_arrive_as_typed() {
    // tmux's Ctrl+B, Ctrl+C, Ctrl+Z ... belong to the program in the terminal.
    for t in all() {
        let mut h = in_terminal(t);
        for key in KEYS.split_whitespace().filter(|k| k.starts_with("Key")) {
            let k = &key[3..];
            assert_eq!(
                h.run(&format!("v ControlLeft v {key} ^ {key} ^ ControlLeft")),
                format!("=LCtrl↓ ={k}↓ ={k}↑ =LCtrl↑"),
                "{t:?}"
            );
        }
        h.assert_all_up();
    }
}

#[test]
fn the_rest_of_such_an_app_keeps_its_shortcuts() {
    for (exe, class, _) in INSIDE_APPS {
        // The editor, and a control that could not be read.
        for control in ["inputarea monaco-mouse-cursor-text", ""] {
            let mut h = in_terminal((exe, class, control));
            assert_eq!(h.chord(&["MetaLeft", "KeyC"]), ["Ctrl+C"], "{exe}");
            assert_eq!(h.chord(&["MetaLeft", "KeyZ"]), ["Ctrl+Z"], "{exe}");
            assert_eq!(h.chord(&["MetaLeft", "KeyB"]), ["Ctrl+B"], "{exe}");
            assert_eq!(h.chord(&["ControlLeft", "KeyB"]), ["Left"], "{exe}");
            h.assert_all_up();
        }
    }
}

#[test]
fn the_apps_own_command_keys_work_from_its_terminal() {
    let gets = |t: Terminal, keys: &[&str]| in_terminal(t).chord(keys).join(" ");
    for t in INSIDE_APPS {
        // Those of the last two were not looked at one by one, so with ⌘ alone they get none.
        let or_nothing = |chord| if [CLAUDE, CHATGPT].contains(t) { "" } else { chord };
        assert_eq!(gets(*t, &["MetaLeft", "KeyP"]), or_nothing("Ctrl+P"), "{t:?}");
        assert_eq!(gets(*t, &["MetaLeft", "KeyK"]), or_nothing("Ctrl+K"), "{t:?}");
        assert_eq!(gets(*t, &["MetaLeft", "KeyF"]), or_nothing("Ctrl+F"), "{t:?}");
        assert_eq!(gets(*t, &["MetaLeft", "Digit3"]), or_nothing("Ctrl+3"), "{t:?}");
        assert_eq!(gets(*t, &["MetaLeft", "Comma"]), "Ctrl+Comma", "{t:?}");
        assert_eq!(gets(*t, &["MetaLeft", "Minus"]), "Ctrl+Minus", "{t:?}");
        // With Shift or Option as well a terminal types nothing, so all of them are the app's.
        assert_eq!(gets(*t, &["ShiftLeft", "MetaLeft", "KeyP"]), "Ctrl+Shift+P", "{t:?}");
        assert_eq!(gets(*t, &["AltLeft", "MetaLeft", "KeyT"]), "Ctrl+Alt+T", "{t:?}");
    }
    assert_eq!(gets(CURSOR, &["MetaLeft", "KeyL"]), "Ctrl+L");
    assert_eq!(gets(VSCODE, &["MetaLeft", "KeyL"]), "");
    assert_eq!(gets(ORCA, &["MetaLeft", "KeyT"]), "Ctrl+T");
    assert_eq!(gets(ORCA, &["MetaLeft", "KeyB"]), "");
    assert_eq!(gets(CURSOR, &["MetaLeft", "KeyG"]), "F3");
    assert_eq!(gets(VSCODE, &["ShiftLeft", "MetaLeft", "KeyG"]), "Shift+F3");
    // The next terminal.
    assert_eq!(gets(CURSOR, &["ShiftLeft", "MetaLeft", "BracketRight"]), "Ctrl+PageDown");
    assert_eq!(gets(VSCODE, &["ShiftLeft", "MetaLeft", "BracketLeft"]), "Ctrl+PageUp");
    assert_eq!(gets(ORCA, &["ShiftLeft", "MetaLeft", "BracketRight"]), "Ctrl+Shift+BracketRight");
}

#[test]
fn command_backspace_deletes_the_line_or_nothing() {
    for t in all() {
        let want = match t.0 {
            "WindowsTerminal.exe" => "Ctrl+Home",
            _ if INSIDE_APPS.contains(&t) => "Ctrl+U",
            _ => "",
        };
        assert_eq!(in_terminal(t).chord(&["MetaLeft", "Backspace"]).join(" "), want, "{t:?}");
    }
}

/// With the user's file after these edits.
fn after((exe, class, control): Terminal, ops: &[Op]) -> Harness {
    let mut h = Harness::new(config(Some(&apply(STARTER, ops, Os::Windows).unwrap()), true));
    h.focus_control(exe, class, control);
    h
}

#[test]
fn a_terminal_the_user_added_is_like_the_shipped_ones() {
    for (t, page, whole) in
        [(("Kiro.exe", "Chrome_WidgetWin_1", XTERM), true, false), (("Rio.exe", "Rio", "Rio"), false, true)]
    {
        let (name, exe, class, control) = ("New".into(), t.0.into(), t.1.into(), t.2.into());
        let f = Front { name, exe, class, control, page, browser: false };
        let mut h = after(t, &library(STARTER, Os::Windows).plan_terminal(&f));
        assert_eq!(h.chord(&["MetaLeft", "KeyC"]), ["Ctrl+Insert"], "{t:?}");
        assert_eq!(h.chord(&["MetaLeft", "KeyV"]), ["Shift+Insert"], "{t:?}");
        for key in ["KeyB", "KeyD", "KeyS", "KeyZ"] {
            assert!(h.chord(&["MetaLeft", key]).is_empty(), "{t:?} {key}");
        }
        let b = h.run("v ControlLeft v KeyB ^ KeyB ^ ControlLeft");
        assert_eq!(b, "=LCtrl↓ =B↓ =B↑ =LCtrl↑", "{t:?}");
        // The rest of the app, where only a part of it is the terminal.
        h.focus_control(t.0, t.1, "other");
        assert_eq!(h.chord(&["MetaLeft", "KeyZ"]).join(" "), if whole { "" } else { "Ctrl+Z" }, "{t:?}");
        h.assert_all_up();
    }
}

#[test]
fn a_terminal_switched_off_is_an_app_like_any_other() {
    for id in ["windows-terminal", "orca-terminal"] {
        let t = if id == "orca-terminal" { ORCA } else { APPS[0] };
        let mut h = after(t, &[Op::EnableApp { id: id.into(), on: false }]);
        assert_eq!(h.chord(&["MetaLeft", "KeyC"]), ["Ctrl+C"], "{id}");
        assert_eq!(h.chord(&["MetaLeft", "KeyV"]), ["Ctrl+V"], "{id}");
        assert_eq!(h.chord(&["ControlLeft", "KeyB"]), ["Left"], "{id}");
        h.assert_all_up();
    }
}
