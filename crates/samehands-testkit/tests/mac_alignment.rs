//! Goldens for the Mac-alignment rows: app window ops (⌘Q, ⌘H, ⌥⌘H, ⌥⌘M, ⌥⌘W, ⌘`; Firefox's own
//! Quit), Emacs-style Control keys (terminals, console windows, Emacs and the Vim GUIs keep a literal
//! Control), Finder conventions in File Explorer, ⌘, in browsers (not in their dialogs), ⌘⌦ — all
//! with the default Scancode Map active and the starter file loaded.

use samehands_testkit::Harness;

fn h() -> Harness {
    Harness::default_map()
}

#[test]
fn control_a_is_line_start_in_text_apps() {
    let mut h = h();
    let out = h.run("v ControlLeft v KeyA ^ KeyA ^ ControlLeft");
    assert_eq!(out, "=LCtrl↓ -LCtrl↑ +Home↓ -Home↑ +LCtrl↓ Mask =LCtrl↑");
    h.assert_all_up();
}

#[test]
fn control_emacs_navigation_and_selection() {
    let mut h = h();
    assert!(h.run("v ControlLeft v KeyE ^ KeyE ^ ControlLeft").contains("+End↓ -End↑"));
    assert!(h.run("v ControlLeft v KeyF ^ KeyF ^ ControlLeft").contains("+Right↓ -Right↑"));
    assert!(h.run("v ControlLeft v KeyB ^ KeyB ^ ControlLeft").contains("+Left↓ -Left↑"));
    assert!(h.run("v ControlLeft v KeyN ^ KeyN ^ ControlLeft").contains("+Down↓ -Down↑"));
    assert!(h.run("v ControlLeft v KeyP ^ KeyP ^ ControlLeft").contains("+Up↓ -Up↑"));
    // ⌃⇧E selects to the line end: Shift stays down, Ctrl is released around the End tap.
    let out = h.run("v ControlLeft v ShiftLeft v KeyE ^ KeyE ^ ShiftLeft ^ ControlLeft");
    assert!(out.contains("-LCtrl↑ +End↓ -End↑"), "{out}");
    assert!(!out.contains("+LCtrl↓ +End"), "{out}");
    h.assert_all_up();
}

#[test]
fn terminals_keep_a_literal_control() {
    let mut h = h();
    h.focus_exe("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS");
    for k in ["KeyA", "KeyE", "KeyF", "KeyB", "KeyN", "KeyP", "KeyH", "KeyD", "KeyK"] {
        let out = h.run(&format!("v ControlLeft v {k} ^ {k} ^ ControlLeft"));
        assert!(!out.contains('+') && !out.contains('-'), "{k} was translated in a terminal: {out}");
    }
    h.assert_all_up();
}

/// Windows that are not Windows Terminal but read Control themselves (group `literal-control`):
/// mintty (Git Bash), PuTTY (tmux or screen over SSH), console windows whatever runs in them
/// (matched by class), and gVim (which reads Control itself, as MacVim does).
const LITERAL_CONTROL_WINDOWS: &[(&str, &str)] = &[
    ("mintty.exe", "mintty"),
    ("putty.exe", "PuTTY"),
    ("cmd.exe", "ConsoleWindowClass"),
    ("powershell.exe", "ConsoleWindowClass"),
    ("gvim.exe", "Vim"),
];

#[test]
fn literal_control_outside_windows_terminal() {
    let mut h = h();
    for &(exe, class) in LITERAL_CONTROL_WINDOWS {
        h.focus_exe(exe, class);
        for (k, os) in [
            ("KeyA", "A"),
            ("KeyE", "E"),
            ("KeyF", "F"),
            ("KeyB", "B"),
            ("KeyN", "N"),
            ("KeyP", "P"),
            ("KeyD", "D"),
            ("KeyK", "K"),
            ("KeyH", "H"),
        ] {
            let out = h.run(&format!("v ControlLeft v {k} ^ {k} ^ ControlLeft"));
            assert_eq!(out, format!("=LCtrl↓ ={os}↓ ={os}↑ =LCtrl↑"), "ctrl {k} in {exe}/{class}");
        }
        // The ⌃⇧ selection rows (C14a–f) stay out too.
        let out = h.run("v ControlLeft v ShiftLeft v KeyA ^ KeyA ^ ShiftLeft ^ ControlLeft");
        assert_eq!(out, "=LCtrl↓ =LShift↓ =A↓ =A↑ =LShift↑ =LCtrl↑", "ctrl shift a in {exe}/{class}");
    }
    // A text app still gets the Mac's Emacs-style Control keys.
    h.focus_exe("notepad.exe", "Notepad");
    assert_eq!(
        h.run("v ControlLeft v KeyA ^ KeyA ^ ControlLeft"),
        "=LCtrl↓ -LCtrl↑ +Home↓ -Home↑ +LCtrl↓ Mask =LCtrl↑"
    );
    assert!(h.run("v ControlLeft v KeyB ^ KeyB ^ ControlLeft").contains("+Left↓ -Left↑"));
    h.assert_all_up();
}

#[test]
fn literal_control_wins_over_the_opt_in_rows() {
    // Even with every opt-in Emacs row on, the protected T24 rows keep these keys literal.
    let user = format!(
        "{}\n[rows]\nenable = [\"C07\", \"C08\", \"C09\", \"C11\"]\n",
        samehands_config::builtin::STARTER
    );
    let mut h = Harness::new(samehands_testkit::config(Some(&user), true));
    for &(exe, class) in LITERAL_CONTROL_WINDOWS {
        h.focus_exe(exe, class);
        for (k, os) in [("KeyD", "D"), ("KeyH", "H"), ("KeyK", "K"), ("KeyO", "O")] {
            let out = h.run(&format!("v ControlLeft v {k} ^ {k} ^ ControlLeft"));
            assert_eq!(out, format!("=LCtrl↓ ={os}↓ ={os}↑ =LCtrl↑"), "ctrl {k} in {exe}/{class}");
        }
    }
    h.assert_all_up();
}

#[test]
fn destructive_emacs_keys_are_off_by_default_and_blocked_in_explorer() {
    let mut h = h();
    // C07, C08, C09 and B18 are off: the physical chords reach the app unchanged.
    assert_eq!(h.run("v ControlLeft v KeyD ^ KeyD ^ ControlLeft"), "=LCtrl↓ =D↓ =D↑ =LCtrl↑");
    assert_eq!(h.run("v ControlLeft v KeyH ^ KeyH ^ ControlLeft"), "=LCtrl↓ =H↓ =H↑ =LCtrl↑");
    assert_eq!(h.run("v ControlLeft v KeyK ^ KeyK ^ ControlLeft"), "=LCtrl↓ =K↓ =K↑ =LCtrl↑");
    assert_eq!(h.run("v MetaLeft v Delete ^ Delete ^ MetaLeft"), "=RCtrl↓ =Delete↓ =Delete↑ =RCtrl↑");
    // In File Explorer and on the desktop the chords that can delete files are swallowed.
    for class in ["CabinetWClass", "Progman", "WorkerW"] {
        h.focus_exe("explorer.exe", class);
        for k in ["KeyD", "KeyK"] {
            let out = h.run(&format!("v ControlLeft v {k} ^ {k} ^ ControlLeft"));
            assert_eq!(out, "=LCtrl↓ =LCtrl↑", "ctrl {k} in {class}");
        }
        let out = h.run("v MetaLeft v Delete ^ Delete ^ MetaLeft");
        assert_eq!(out, "=RCtrl↓ =RCtrl↑", "cmd+forwarddelete in {class}");
    }
    h.assert_all_up();
}

#[test]
fn destructive_emacs_keys_can_be_enabled() {
    let user = format!(
        "{}\n[rows]\nenable = [\"C07\", \"C08\", \"C09\", \"B18\"]\n",
        samehands_config::builtin::STARTER
    );
    let mut h = Harness::new(samehands_testkit::config(Some(&user), true));
    assert!(h.run("v ControlLeft v KeyD ^ KeyD ^ ControlLeft").contains("+Delete↓ -Delete↑"));
    assert!(h.run("v ControlLeft v KeyH ^ KeyH ^ ControlLeft").contains("+Backspace↓ -Backspace↑"));
    let out = h.run("v ControlLeft v KeyK ^ KeyK ^ ControlLeft");
    assert!(out.contains("+LShift↓ +End↓ -End↑ -LShift↑ +Delete↓ -Delete↑"), "{out}");
    // One release and one restore of Cmd's Right Ctrl around both strokes, never Ctrl in between.
    let out = h.run("v MetaLeft v Delete ^ Delete ^ MetaLeft");
    assert_eq!(out, "=RCtrl↓ -RCtrl↑ +LShift↓ +End↓ -End↑ -LShift↑ +Delete↓ -Delete↑ +RCtrl↓ Mask =RCtrl↑");
    // Still swallowed in File Explorer and on the desktop (protected safety rows beat the global rows).
    for class in ["CabinetWClass", "Progman"] {
        h.focus_exe("explorer.exe", class);
        assert_eq!(h.run("v ControlLeft v KeyD ^ KeyD ^ ControlLeft"), "=LCtrl↓ =LCtrl↑", "{class}");
        assert_eq!(h.run("v ControlLeft v KeyK ^ KeyK ^ ControlLeft"), "=LCtrl↓ =LCtrl↑", "{class}");
        assert_eq!(h.run("v MetaLeft v Delete ^ Delete ^ MetaLeft"), "=RCtrl↓ =RCtrl↑", "{class}");
    }
    // Windows Terminal: PSReadLine's ForwardDeleteInput (T20) for B18, literal Control for the rest.
    h.focus_exe("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS");
    let out = h.run("v MetaLeft v Delete ^ Delete ^ MetaLeft");
    assert!(out.contains("+End↓ -End↑") && !out.contains("LShift"), "WT: Ctrl+End: {out}");
    assert_eq!(h.run("v ControlLeft v KeyH ^ KeyH ^ ControlLeft"), "=LCtrl↓ =H↓ =H↑ =LCtrl↑");
    h.assert_all_up();
}

#[test]
fn app_window_operations() {
    let mut h = h();
    let out = h.run("v MetaLeft v Backquote ^ Backquote ^ MetaLeft");
    assert_eq!(out, "=RCtrl↓ Call(App(CycleWindows { reverse: false })) =RCtrl↑");
    let out = h.run("v ShiftLeft v MetaLeft v Backquote ^ Backquote ^ MetaLeft ^ ShiftLeft");
    assert!(out.contains("Call(App(CycleWindows { reverse: true }))"), "{out}");
    assert!(h.run("v MetaLeft v KeyH ^ KeyH ^ MetaLeft").contains("Call(App(Hide))"));
    assert!(
        h.run("v AltLeft v MetaLeft v KeyH ^ KeyH ^ MetaLeft ^ AltLeft").contains("Call(App(HideOthers))")
    );
    assert!(
        h.run("v AltLeft v MetaLeft v KeyM ^ KeyM ^ MetaLeft ^ AltLeft")
            .contains("Call(App(MinimizeWindows))")
    );
    assert!(
        h.run("v AltLeft v MetaLeft v KeyW ^ KeyW ^ MetaLeft ^ AltLeft").contains("Call(App(CloseWindows))")
    );
    h.focus_exe("chrome.exe", "Chrome_WidgetWin_1");
    assert!(h.run("v MetaLeft v KeyQ ^ KeyQ ^ MetaLeft").contains("Call(App(Quit))"));
    // Explorer and the desktop keep ⌘Q swallowed (Alt+F4 there would open Shut Down).
    h.focus_exe("explorer.exe", "CabinetWClass");
    assert_eq!(h.run("v MetaLeft v KeyQ ^ KeyQ ^ MetaLeft"), "=RCtrl↓ =RCtrl↑");
    h.assert_all_up();
}

#[test]
fn finder_conventions_in_file_explorer() {
    let mut h = h();
    h.focus_exe("explorer.exe", "CabinetWClass");
    let out = h.run("v MetaLeft v ArrowDown ^ ArrowDown ^ MetaLeft");
    assert!(out.contains("+Enter↓ -Enter↑"), "⌘↓ opens: {out}");
    let out = h.run("v MetaLeft v KeyI ^ KeyI ^ MetaLeft");
    assert!(out.contains("+LAlt↓ +Enter↓ -Enter↑ -LAlt↑"), "⌘I = properties: {out}");
    h.assert_all_up();
}

#[test]
fn cmd_comma_opens_browser_settings() {
    let mut h = h();
    h.focus_exe("chrome.exe", "Chrome_WidgetWin_1");
    let out = h.run("v MetaLeft v Comma ^ Comma ^ MetaLeft");
    // Right Ctrl released, a new tab, the address bar focused, the settings URL typed with no
    // modifier held ("chrome://settings" is 17 UTF-16 units), any inline autocompletion
    // deleted, Enter.
    let url = "U↓ U↑ ".repeat("chrome://settings".len());
    let want = format!(
        "=RCtrl↓ -RCtrl↑ +LCtrl↓ +T↓ -T↑ -LCtrl↑ +LCtrl↓ +L↓ -L↑ -LCtrl↑ {url}+Delete↓ -Delete↑ +Enter↓ -Enter↑"
    );
    assert!(out.starts_with(&want), "{out}");
    h.assert_all_up();
}

#[test]
fn cmd_comma_in_a_browser_dialog_types_nothing() {
    // A browser's Windows dialogs (#32770: Save As, Open, the system Print dialog) are not its main
    // window: W14 would type the settings URL into them and press Enter (Save, Print). They get the
    // plain Ctrl+, chord instead.
    let mut h = h();
    for exe in ["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe"] {
        h.focus_exe(exe, "#32770");
        let out = h.run("v MetaLeft v Comma ^ Comma ^ MetaLeft");
        assert_eq!(out, "=RCtrl↓ =Comma↓ =Comma↑ =RCtrl↑", "{exe}/#32770");
    }
    // The main windows keep W14.
    for (exe, class, url) in [
        ("msedge.exe", "Chrome_WidgetWin_1", "edge://settings"),
        ("brave.exe", "Chrome_WidgetWin_1", "brave://settings"),
        ("firefox.exe", "MozillaWindowClass", "about:preferences"),
    ] {
        h.focus_exe(exe, class);
        let out = h.run("v MetaLeft v Comma ^ Comma ^ MetaLeft");
        let typed = "U↓ U↑ ".repeat(url.len());
        let want = format!(
            "+LCtrl↓ +T↓ -T↑ -LCtrl↑ +LCtrl↓ +L↓ -L↑ -LCtrl↑ {typed}+Delete↓ -Delete↑ +Enter↓ -Enter↑"
        );
        assert!(out.contains(&want), "{exe}/{class}: {out}");
    }
    h.assert_all_up();
}

#[test]
fn cmd_q_in_firefox_is_firefox_quit() {
    // Firefox's own Quit (Ctrl+Shift+Q) keeps every window for the next start; closing the windows
    // one at a time (quit_app) would not.
    let mut h = h();
    h.focus_exe("firefox.exe", "MozillaWindowClass");
    assert_eq!(h.run("v MetaLeft v KeyQ ^ KeyQ ^ MetaLeft"), "=RCtrl↓ +LShift↓ +Q↓ -Q↑ -LShift↑ =RCtrl↑");
    // Other browsers still close every window (no menu macros in M1).
    h.focus_exe("msedge.exe", "Chrome_WidgetWin_1");
    assert_eq!(h.run("v MetaLeft v KeyQ ^ KeyQ ^ MetaLeft"), "=RCtrl↓ Call(App(Quit)) =RCtrl↑");
    h.assert_all_up();
}

#[test]
fn ctrl_o_opt_in_breaks_the_line_without_enter() {
    // Off by default: physical Control+O reaches the app unchanged.
    let mut h = h();
    assert_eq!(h.run("v ControlLeft v KeyO ^ KeyO ^ ControlLeft"), "=LCtrl↓ =O↓ =O↑ =LCtrl↑");
    // Switched on, C11 is Shift+Enter then Left: a line break that a chat composer does not send.
    let user = format!("{}\n[rows]\nenable = [\"C11\"]\n", samehands_config::builtin::STARTER);
    let mut h = Harness::new(samehands_testkit::config(Some(&user), true));
    for (exe, class) in [("notepad.exe", "Notepad"), ("slack.exe", "Chrome_WidgetWin_1")] {
        h.focus_exe(exe, class);
        let out = h.run("v ControlLeft v KeyO ^ KeyO ^ ControlLeft");
        assert_eq!(
            out, "=LCtrl↓ -LCtrl↑ +LShift↓ +Enter↓ -Enter↑ -LShift↑ +Left↓ -Left↑ +LCtrl↓ Mask =LCtrl↑",
            "{exe}"
        );
    }
    h.assert_all_up();
}

#[test]
fn cmd_forward_delete_is_opt_in() {
    // B18 ships off (no macOS default; Shift+End, Delete would delete files outside text fields): the
    // physical chord passes as Ctrl+Delete, as before this row existed.
    let mut h = h();
    assert_eq!(h.run("v MetaLeft v Delete ^ Delete ^ MetaLeft"), "=RCtrl↓ =Delete↓ =Delete↑ =RCtrl↑");
    // In a terminal an unbound Cmd chord is swallowed (the terminal policy: a shell never receives a
    // stray Ctrl chord from Cmd).
    h.focus_exe("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS");
    assert_eq!(h.run("v MetaLeft v Delete ^ Delete ^ MetaLeft"), "=RCtrl↓ =RCtrl↑");
    h.assert_all_up();
}

#[test]
fn clipboard_history_on_opt_cmd_v() {
    let mut h = h();
    let out = h.run("v AltLeft v MetaLeft v KeyV ^ KeyV ^ MetaLeft ^ AltLeft");
    assert!(out.contains("+LWin↓ +V↓ -V↑ -LWin↑"), "⌥⌘V = Win+V: {out}");
    h.assert_all_up();
}

#[test]
fn mac_browser_chords() {
    let mut h = Harness::option_held_back();
    h.focus_exe("chrome.exe", "Chrome_WidgetWin_1");
    let out = h.run("v AltLeft v MetaLeft v KeyC ^ KeyC ^ MetaLeft ^ AltLeft");
    assert!(out.contains("C↓") && out.contains("Shift↓") && !out.contains("LAlt"), "⌥⌘C = inspect: {out}");
    let out = h.run("v AltLeft v MetaLeft v KeyB ^ KeyB ^ MetaLeft ^ AltLeft");
    assert!(out.contains("+O↓") && out.contains("Shift↓"), "⌥⌘B = bookmarks: {out}");
    let out = h.run("v AltLeft v MetaLeft v KeyF ^ KeyF ^ MetaLeft ^ AltLeft");
    assert!(out.contains("+K↓") && !out.contains("LAlt"), "⌥⌘F = search the web: {out}");
    let out = h.run("v ShiftLeft v MetaLeft v KeyH ^ KeyH ^ MetaLeft ^ ShiftLeft");
    assert!(out.contains("+LAlt↓") && out.contains("+Home↓"), "⇧⌘H = home page: {out}");
    // Firefox shows the history there, and leaving the page would be a bad surprise.
    h.focus_exe("firefox.exe", "MozillaWindowClass");
    let out = h.run("v ShiftLeft v MetaLeft v KeyH ^ KeyH ^ MetaLeft ^ ShiftLeft");
    assert!(out.contains("H↓") && !out.contains("Home"), "⇧⌘H = history in Firefox: {out}");
    h.assert_all_up();
}

#[test]
fn go_to_folder_in_file_explorer() {
    let mut h = h();
    h.focus_exe("explorer.exe", "CabinetWClass");
    let out = h.run("v ShiftLeft v MetaLeft v KeyG ^ KeyG ^ MetaLeft ^ ShiftLeft");
    assert!(out.contains("+LAlt↓") && out.contains("+D↓") && !out.contains("F3"), "{out}");
    h.assert_all_up();
}

#[test]
fn vs_code_goes_back_and_folds_as_on_the_mac() {
    let mut h = Harness::option_held_back();
    h.focus_exe("Code.exe", "Chrome_WidgetWin_1");
    let out = h.run("v ControlLeft v Minus ^ Minus ^ ControlLeft");
    assert!(out.contains("+LAlt↓") && out.contains("+Left↓"), "⌃- = back, not zoom: {out}");
    let out = h.run("v ControlLeft v ShiftLeft v Minus ^ Minus ^ ShiftLeft ^ ControlLeft");
    assert!(out.contains("+LAlt↓") && out.contains("+Right↓"), "⌃⇧- = forward: {out}");
    let out = h.run("v AltLeft v MetaLeft v BracketLeft ^ BracketLeft ^ MetaLeft ^ AltLeft");
    assert!(out.contains("Shift↓") && !out.contains("LAlt"), "⌥⌘[ = fold: {out}");
    h.assert_all_up();
}
