//! Mac shortcuts on Linux: what the built-in data makes of them. The keys were tried on Ubuntu 24.04
//! and 26.04 (`qa/ubuntu`).

use samehands_config::explain::{ContextSel, explain};
use samehands_config::shortcuts::library;
use samehands_config::{
    AdvisoryFacts, CompileOutput, HostFacts, Severity, SourceFile, builtin, compile, with_builtins,
};
use samehands_core::context::AppFacts;
use samehands_core::{Convention, Os};

fn starter() -> CompileOutput {
    let user =
        SourceFile::new("samehands.toml", samehands_config::FileKind::User, builtin::starter(Os::Linux));
    compile(&with_builtins(vec![user]), &HostFacts::on(Os::Linux), &AdvisoryFacts::default(), 1, true)
}

fn gets(out: &CompileOutput, chord: &str, place: &str) -> String {
    let place = match place {
        "" => ContextSel::Global,
        app => ContextSel::App(app.into()),
    };
    let text = explain(out, chord, &place, false, "in the program").unwrap();
    text.lines().find_map(|l| l.strip_prefix("binding    ")).unwrap().to_string()
}

/// `(chord, what the system gets)` in one app, or anywhere for "".
fn check(place: &str, table: &[(&str, &str)]) {
    let out = starter();
    let wrong: Vec<String> = table
        .iter()
        .map(|(chord, want)| (chord, want, gets(&out, chord, place)))
        .filter(|(_, want, got)| !got.contains(*want))
        .map(|(chord, want, got)| format!("{chord}: {got}, not {want}"))
        .collect();
    assert!(wrong.is_empty(), "{place}:\n{}", wrong.join("\n"));
}

#[test]
fn the_built_in_data_and_the_starter_have_no_complaints_on_linux() {
    let out = starter();
    let loud = out.diagnostics.iter().filter(|d| d.severity > Severity::Info);
    assert_eq!(loud.map(|d| d.to_string()).collect::<Vec<_>>(), [""; 0]);
}

#[test]
fn shortcuts_that_windows_and_linux_share() {
    check(
        "",
        &[
            ("cmd+c", "Native"),
            ("cmd+v", "Native"),
            ("cmd+z", "Native"),
            ("opt+shift+cmd+v", "[Ctrl+Shift+V]"),
            ("cmd+left", "[Home]"),
            ("opt+left", "[Ctrl+Left]"),
            ("cmd+backspace", "[Shift+Home, Backspace]"),
            ("ctrl+a", "[Home]"),
        ],
    );
}

#[test]
fn shortcuts_of_the_desktop() {
    check(
        "",
        &[
            ("shift+cmd+z", "Native"), // Ctrl+Shift+Z, as the keys say themselves
            ("cmd+g", "Native"),
            ("shift+cmd+g", "Native"),
            ("cmd+tab", "Held session `super_tab`"),
            ("cmd+`", "Held session `super_grave`"),
            ("cmd+space", "[Super]"),
            ("ctrl+up", "[Super]"),
            ("ctrl+left", "[Ctrl+Alt+Left]"),
            ("ctrl+right", "[Ctrl+Alt+Right]"),
            ("cmd+f3", "[Super+D]"),
            ("ctrl+space", "[Super+Space]"),
            ("ctrl+opt+space", "Held session `super_space`"),
            ("ctrl+cmd+space", "[Super+.]"),
            ("shift+cmd+3", "[Shift+Printscreen]"),
            ("shift+cmd+4", "[Printscreen]"),
            ("shift+cmd+5", "[Printscreen]"),
            ("cmd+.", "[Escape]"), // Ctrl+. is the emoji panel in the desktop's own apps
            ("ctrl+escape", "Native"),
            ("cmd+m", "Syscommand(Minimize)"),
            ("ctrl+cmd+f", "Syscommand(FullscreenToggle)"),
            ("cmd+q", "App(Quit)"),
            ("cmd+h", "App(Hide)"),
            ("ctrl+cmd+q", "Lock"),
            ("opt+cmd+escape", "TaskManager"),
        ],
    );
}

/// The four of the user's own, as far as Linux has something for them.
#[test]
fn the_starter_has_its_own_rows() {
    check(
        "",
        &[("shift+cmd+v", "Native"), ("opt+cmd+left", "[Super+Left]"), ("opt+cmd+right", "[Super+Right]")],
    );
}

/// With nothing selected, Ctrl+Shift+C stops the program in Ubuntu 26.04's terminal; Ctrl+Insert never does.
#[test]
fn terminals_of_the_gnome_kind() {
    for app in ["gnome-terminal", "ptyxis"] {
        check(
            app,
            &[
                ("cmd+c", "[Ctrl+Insert]"),
                ("cmd+v", "[Ctrl+Shift+V]"),
                ("ctrl+c", "Native"),
                ("ctrl+a", "Native"),
                ("cmd+z", "Swallow"),
                ("cmd+k", "Swallow"),
                ("cmd+t", "[Ctrl+Shift+T]"),
                ("cmd+n", "[Ctrl+Shift+N]"),
                ("cmd+w", "[Ctrl+Shift+W]"),
                ("cmd+f", "[Ctrl+Shift+F]"),
                ("cmd+=", "[Ctrl+Shift+=]"),
                ("cmd+1", "[Alt+1]"),
                ("cmd+9", "[Alt+9]"),
                ("shift+cmd+]", "[Ctrl+Pagedown]"),
                ("shift+cmd+[", "[Ctrl+Pageup]"),
                ("ctrl+cmd+f", "[F11]"),
            ],
        );
    }
    check("ptyxis", &[("cmd+a", "[Ctrl+Shift+A]")]);
    // It has no shortcut for this.
    check("gnome-terminal", &[("cmd+a", "Swallow")]);
}

#[test]
fn other_terminals_copy_with_shift() {
    for app in ["konsole", "kitty", "alacritty", "wezterm", "foot", "ghostty"] {
        check(app, &[("cmd+c", "[Ctrl+Shift+C]"), ("cmd+v", "[Ctrl+Shift+V]"), ("cmd+z", "Swallow")]);
    }
}

#[test]
fn apps_with_their_own_ways() {
    check(
        "firefox",
        &[("cmd+1", "[Alt+1]"), ("cmd+9", "[Alt+9]"), ("cmd+q", "Native"), ("cmd+y", "[Ctrl+H]")],
    );
    check("nautilus", &[("shift+cmd+g", "[Ctrl+L]"), ("cmd+up", "[Alt+Up]"), ("cmd+backspace", "[Delete]")]);
    check("nautilus", &[("cmd+1", "[Alt+1]"), ("cmd+i", "[Alt+Enter]")]);
    // The terminal in it is no window of its own, and Ctrl+C would stop its program.
    check(
        "vscode",
        &[("cmd+c", "[Ctrl+Insert]"), ("cmd+g", "[F3]"), ("cmd+1", "Native"), ("cmd+.", "Native")],
    );
}

/// A virtual keyboard has keys and no letters: which key types what is up to the desktop there.
#[test]
fn nothing_types_text_on_linux() {
    check("chrome", &[("cmd+,", "not available on Linux")]);
    let user = "version = 1\n[bind]\n\"cmd+j\" = { text = \"hello\" }\n";
    let files =
        with_builtins(vec![SourceFile::new("samehands.toml", samehands_config::FileKind::User, user)]);
    let out = compile(&files, &HostFacts::on(Os::Linux), &AdvisoryFacts::default(), 1, true);
    assert!(gets(&out, "cmd+j", "").contains("Native"));
    let said: Vec<String> =
        out.diagnostics.iter().filter(|d| d.code == "SH5007").map(|d| d.to_string()).collect();
    assert!(said.iter().any(|d| d.contains("cannot type text on Linux")), "{said:?}");
}

/// Neither what only Windows has, nor kinds of app that Linux has none of.
#[test]
fn the_window_offers_what_linux_has() {
    let places =
        |text: &str| -> Vec<String> { library(text, Os::Linux).places.into_iter().map(|p| p.name).collect() };
    let shipped = places(builtin::starter(Os::Linux));
    for (name, there) in [("Terminals", true), ("Files", true), ("Terminals inside other apps", false)] {
        assert_eq!(shipped.iter().any(|p| p == name), there, "{name}");
    }
    let own = "version = 1\n[group.mine]\ntitle = \"Mine\"\n[group.mine.bind]\n\"cmd+j\" = \"edit.copy\"\n";
    assert!(places(own).iter().any(|p| p == "Mine"), "a group of the user's own, though it is empty yet");
    let lib = library(builtin::starter(Os::Linux), Os::Linux);
    let offered = |id: &str| lib.actions.iter().any(|a| a.id == id);
    assert!(offered("edit.copy") && offered("desktop.mission_control"));
    assert!(!offered("system.start_menu") && !offered("clipboard.history"));
}

/// The names the windows really have there, in a Wayland session and in an X11 one.
#[test]
fn the_apps_of_ubuntu_are_known() {
    let out = starter();
    for (class, exe, app) in [
        ("org.gnome.terminal", "gnome-terminal-server", "gnome-terminal"),
        ("gnome-terminal", "gnome-terminal-server", "gnome-terminal"),
        ("org.gnome.ptyxis", "ptyxis", "ptyxis"),
        ("org.gnome.nautilus", "nautilus", "nautilus"),
        ("firefox_firefox", "firefox", "firefox"),
        ("google-chrome", "chrome", "chrome"),
        ("code", "code", "vscode"),
        ("org.kde.konsole", "konsole", "konsole"),
        ("org.gnome.texteditor", "gnome-text-editor", "global"),
    ] {
        let facts = AppFacts { window_class: class.into(), exe_name: exe.into(), ..AppFacts::default() };
        assert_eq!(out.config.resolver.resolve(&facts).3, app, "{class}");
    }
}

/// Class names there differ in capitals between systems and versions.
#[test]
fn capitals_in_a_window_name_do_not_matter_on_linux() {
    let user = "version = 1\n[app.mine]\nmatch.linux = { class = [\"Org.Mine.App\"] }\n";
    let files =
        with_builtins(vec![SourceFile::new("samehands.toml", samehands_config::FileKind::User, user)]);
    let out = compile(&files, &HostFacts::on(Os::Linux), &AdvisoryFacts::default(), 1, false);
    let facts = AppFacts { window_class: "org.mine.app".into(), ..AppFacts::default() };
    assert_eq!(out.config.resolver.resolve(&facts).3, "mine");
}

#[test]
fn windows_shortcuts_need_nothing_on_linux() {
    assert_eq!(Os::Linux.shortcuts(), Convention::Win);
    let user = "version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"pc\"\n";
    let files =
        with_builtins(vec![SourceFile::new("samehands.toml", samehands_config::FileKind::User, user)]);
    let out = compile(&files, &HostFacts::on(Os::Linux), &AdvisoryFacts::default(), 1, false);
    assert!(out.keyboard.desired_map.is_empty());
}

#[test]
fn an_unknown_app_gets_a_hint_that_works_here() {
    let unknown = ContextSel::App("nobody".into());
    let hint = |os| {
        let out = compile(&with_builtins(vec![]), &HostFacts::on(os), &AdvisoryFacts::default(), 1, true);
        explain(&out, "cmd+c", &unknown, false, "").unwrap_err()
    };
    assert!(hint(Os::Linux).contains("--class <name>"), "{}", hint(Os::Linux));
    assert!(hint(Os::Windows).contains("--exe <name>"), "{}", hint(Os::Windows));
}
