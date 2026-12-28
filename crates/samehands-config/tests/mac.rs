//! Windows shortcuts on a Mac: the built-in list and the starter file. What the keys become is in
//! `samehands-testkit/tests/mac.rs`; nobody has tried them on a real Mac yet.

use samehands_config::edit::{NewValue, Op, apply};
use samehands_config::explain::{ContextSel, explain};
use samehands_config::labels::user_chord;
use samehands_config::model::Scope;
use samehands_config::shortcuts::{Clash, RowOrigin, RowState, check, library, row_caps};
use samehands_config::{
    AdvisoryFacts, CompileOutput, FileKind, HostFacts, Severity, SourceFile, builtin, compile, with_builtins,
};
use samehands_core::{Convention, Os, Trigger};

fn with(user: &str, host: Os) -> CompileOutput {
    let user = SourceFile::new("samehands.toml", FileKind::User, user);
    compile(&with_builtins(vec![user]), &HostFacts::on(host), &AdvisoryFacts::default(), 1, true)
}

fn loud(out: &CompileOutput) -> Vec<String> {
    out.diagnostics.iter().filter(|d| d.severity > Severity::Info).map(|d| d.to_string()).collect()
}

#[test]
fn the_built_in_data_and_the_starter_have_no_complaints_on_a_mac() {
    assert_eq!(loud(&with(builtin::starter(Os::Macos), Os::Macos)), [""; 0]);
}

/// The list for a Mac is for a Mac: whoever wants the computer's own shortcuts gets no rows from it.
#[test]
fn windows_shortcuts_change_nothing_on_windows_and_linux() {
    let user = "version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"apple\"\n";
    for host in [Os::Windows, Os::Linux] {
        assert!(with(user, host).explain.is_empty(), "{host:?}");
    }
}

/// Shortcuts are written as the people who are used to them write them: what is pressed the Windows way, and
/// what the Mac gets the Mac's way.
#[test]
fn what_is_pressed_is_written_the_windows_way() {
    let lib = library(builtin::starter(Os::Macos), Os::Macos);
    let row = |chord: &str| {
        let t = Trigger::parse(chord, Convention::Win).unwrap().0;
        let r = lib.rows.iter().find(|r| r.trigger == t && r.scope == Scope::Global).expect(chord);
        (user_chord(&r.trigger), row_caps(r).join(" "), r.result.clone())
    };
    let is = |pressed: &str, caps: &str, result: &str| (pressed.into(), caps.into(), result.into());
    assert_eq!(row("ctrl+c"), is("Ctrl+C", "Ctrl C", "⌘C"));
    assert_eq!(row("ctrl+shift+v"), is("Ctrl+Shift+V", "Ctrl Shift V", "⌥⇧⌘V"));
    assert_eq!(row("win+shift+s"), is("Win+Shift+S", "Win Shift S", "⌃⇧⌘4"));
    assert_eq!(row("alt+f4"), is("Alt+F4", "Alt F4", "⌘Q"));
    assert_eq!(row("ctrl+left"), is("Ctrl+Left", "Ctrl Left", "⌥←"));
    // The Print Screen key of a Windows keyboard is this one to a Mac.
    assert_eq!(row("f13"), is("F13", "F13", "⌃⇧⌘4"));
    assert_eq!(row("tap:win").0, "tap Win");
}

#[test]
fn the_search_understands_both_ways() {
    let lib = library(builtin::starter(Os::Macos), Os::Macos);
    let finds = |q: &str| {
        let rows = lib.rows.iter().filter(|r| r.matches(q));
        let mut found: Vec<_> = rows.map(|r| user_chord(&r.trigger)).collect();
        found.dedup();
        found
    };
    for q in ["ctrl+shift+v", "Ctrl+Shift+V", "ctrl shift v", "Control+Shift+V"] {
        assert_eq!(finds(q), ["Ctrl+Shift+V"], "{q}");
    }
    assert_eq!(finds("win+l"), ["Win+L"]);
    assert_eq!(finds("⌘Q"), ["Alt+F4"]);
}

/// The settings of a Windows PC can come along to a Mac. Their rows are Mac shortcuts, and a new one is not.
#[test]
fn a_new_row_is_read_the_way_it_was_meant() {
    let from_a_pc = builtin::starter(Os::Windows);
    let ops = [
        Op::Shortcuts(Convention::Win),
        Op::Set {
            scope: Scope::Global,
            trigger: Trigger::parse("ctrl+shift+k", Convention::Win).unwrap().0,
            value: NewValue::Action("screenshot.screen_to_file".into()),
        },
    ];
    let text = apply(from_a_pc, &ops, Os::Macos).unwrap();
    assert!(text.contains("\"win:ctrl+shift+k\" = "), "{text}");
    let row = |text: &str| {
        let lib = library(text, Os::Macos);
        let mut own = lib.rows.into_iter().filter(|r| r.origin != RowOrigin::Default);
        let r = own.find(|r| user_chord(&r.trigger) == "Ctrl+Shift+K");
        r.map(|r| (r.state, r.result))
    };
    assert_eq!(row(&text), Some((RowState::On, "⇧⌘3".into())), "{text}");
    // It is found again under that name.
    let Op::Set { scope, trigger, .. } = ops[1].clone() else { panic!() };
    let text = apply(&text, &[Op::Remove { scope, trigger }], Os::Macos).unwrap();
    assert_eq!(row(&text), None, "{text}");
}

/// A shortcut without a key to hold would take a letter away.
#[test]
fn a_letter_alone_is_for_typing() {
    let text = builtin::starter(Os::Macos);
    let t = Trigger::parse("k", Convention::Win).unwrap().0;
    let says = check(&library(text, Os::Macos), text, &Scope::Global, &t, None);
    let hold = "K is needed for typing. Hold Ctrl, Alt or the Windows key with it.";
    assert_eq!(says, [Clash::Refuse(hold.into())]);
}

/// No key event of a Mac means "play": such a row says so instead of doing nothing.
#[test]
fn a_key_that_no_mac_has() {
    let user = "version = 1\n[profile]\nshortcuts = \"windows\"\nconvention = \"win\"\n\
                [bind]\n\"ctrl+alt+p\" = \"media.play_pause\"\n\"ctrl+alt+m\" = \"media.mute\"\n";
    let out = with(user, Os::Macos);
    let what = |chord: &str| explain(&out, chord, &ContextSel::Global, false, "in the program").unwrap();
    assert!(what("ctrl+alt+p").contains("Play or pause is not available on Mac"), "{}", what("ctrl+alt+p"));
    assert!(what("ctrl+alt+m").contains("[Mute]"), "{}", what("ctrl+alt+m"));
}

/// A terminal that nobody knows would get ⌘C for Ctrl+C, and the program in it would go on.
#[test]
fn in_a_terminal_control_is_the_shells() {
    let out = with(builtin::starter(Os::Macos), Os::Macos);
    let bundles = [
        "com.apple.Terminal",
        "com.googlecode.iterm2",
        "com.mitchellh.ghostty",
        "net.kovidgoyal.kitty",
        "com.github.wez.wezterm",
        "org.alacritty",
        "dev.warp.Warp-Stable",
        "co.zeit.hyper",
        "org.tabby",
    ];
    let what = |chord: &str, bundle: &str| {
        let there = ContextSel::Exe(String::new(), Some(bundle.into()));
        explain(&out, chord, &there, false, "in the program").unwrap()
    };
    for bundle in bundles {
        assert!(what("ctrl+c", bundle).contains("PX01"), "{bundle}: {}", what("ctrl+c", bundle));
        assert!(what("ctrl+shift+c", bundle).contains("PX03"), "{bundle}: {}", what("ctrl+shift+c", bundle));
    }
    assert!(
        what("ctrl+c", "com.apple.TextEdit").contains("PA02"),
        "{}",
        what("ctrl+c", "com.apple.TextEdit")
    );
}
