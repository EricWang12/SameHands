//! One settings file and one set of data for several systems: what counts where.

use samehands_config::explain::{ContextSel, explain};
use samehands_config::{
    AdvisoryFacts, CompileOutput, FileKind, HostFacts, Severity, SourceFile, compile, with_builtins,
};
use samehands_core::config::Gate;
use samehands_core::{Key, Os, Role, Side};

fn on(os: Os, user: &str) -> CompileOutput {
    let text = format!("version = 1\n{user}");
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, text)]);
    compile(&files, &HostFacts::on(os), &AdvisoryFacts::default(), 1, true)
}

/// The `binding` line of `samehands explain`: what the system gets for a chord.
fn gets(out: &CompileOutput, chord: &str, place: ContextSel) -> String {
    let text = explain(out, chord, &place, false, "in the program").unwrap();
    let line = text.lines().find_map(|l| l.strip_prefix("binding    ")).unwrap();
    line.to_string()
}

fn everywhere(os: Os, user: &str, chord: &str) -> String {
    gets(&on(os, user), chord, ContextSel::Global)
}

#[test]
fn what_is_written_for_windows_counts_on_linux_and_the_other_way_round() {
    let user = |os: &str, keys: &str| {
        format!("[action.\"user.x\".impl]\n{os} = {{ {keys} }}\n[bind]\n\"cmd+j\" = \"user.x\"\n")
    };
    for (written, here) in [("windows", Os::Linux), ("linux", Os::Windows)] {
        let got = |keys| everywhere(here, &user(written, keys), "cmd+j");
        assert!(got("chord = \"ctrl+alt+x\"").contains("[Ctrl+Alt+X]"), "{written}");
        assert!(got("seq = [\"home\", \"shift+end\"]").contains("[Home, Shift+End]"), "{written}");
        assert!(got("builtin = \"lock\"").contains("Lock"), "{written}");
        assert!(got("unsupported = \"block\"").starts_with("Swallow"), "{written}");
    }
    assert!(everywhere(Os::Linux, &user("macos", "chord = \"ctrl+x\""), "cmd+j").starts_with("Unsupported"));
}

#[test]
fn keys_with_the_windows_key_do_not_carry_over() {
    let user = "[action.\"user.x\"]\ntitle = \"Frobnicate\"\nimpl.windows = { chord = \"win+x\" }\n\
                [action.\"user.y\"]\ntitle = \"Twiddle\"\nimpl.windows = { seq = [\"ctrl+a\", \"win+x\"] }\n\
                [bind]\n\"cmd+j\" = \"user.x\"\n\"cmd+k\" = \"user.y\"\n";
    let out = on(Os::Linux, user);
    let what = gets(&out, "cmd+j", ContextSel::Global);
    assert_eq!(what, "Unsupported: notice \"Frobnicate is not available on Linux\", swallowed");
    // Half a macro would be worse than none.
    assert!(gets(&out, "cmd+k", ContextSel::Global).starts_with("Unsupported"));
    let there = on(Os::Windows, user);
    assert!(gets(&there, "cmd+j", ContextSel::Global).contains("[Win+X]"));
}

#[test]
fn what_is_written_for_this_system_wins() {
    let user = "[action.\"user.x\".impl]\nwindows = { chord = \"ctrl+y\" }\nlinux = { chord = \"super+z\" }\n\
                [bind]\n\"cmd+j\" = \"user.x\"\n";
    assert!(everywhere(Os::Linux, user, "cmd+j").contains("[Super+Z]"));
    assert!(everywhere(Os::Windows, user, "cmd+j").contains("[Ctrl+Y]"));
}

#[test]
fn the_place_comes_before_the_system() {
    let user = "[action.\"user.x\".impl]\nlinux = { chord = \"ctrl+y\" }\n\
                [[action.\"user.x\".scoped]]\nscope = \"group:mine\"\nimpl.windows = { chord = \"ctrl+m\" }\n\
                [group.mine]\n[app.here]\ngroups = [\"mine\"]\nmatch.linux = { class = [\"here\"] }\n\
                [bind]\n\"cmd+j\" = \"user.x\"\n";
    let out = on(Os::Linux, user);
    assert!(gets(&out, "cmd+j", ContextSel::Global).contains("[Ctrl+Y]"));
    assert!(gets(&out, "cmd+j", ContextSel::App("here".into())).contains("[Ctrl+M]"));
}

/// The data says for Linux only what is different there, so it says nothing about Windows.
#[test]
fn an_exception_for_linux_is_none_on_windows() {
    let user = "[action.\"user.x\".impl]\nwindows = { chord = \"ctrl+y\" }\n\
                [[action.\"user.x\".scoped]]\nscope = \"app:here\"\nimpl.linux = { chord = \"ctrl+m\" }\n\
                [app.here.match]\nwindows = { exe = [\"here.exe\"] }\nlinux = { class = [\"here\"] }\n\
                [bind]\n\"cmd+j\" = \"user.x\"\n";
    let here = |os| gets(&on(os, user), "cmd+j", ContextSel::App("here".into()));
    assert!(here(Os::Windows).contains("[Ctrl+Y]"), "{}", here(Os::Windows));
    assert!(here(Os::Linux).contains("[Ctrl+M]"));
}

#[test]
fn one_entry_can_be_for_several_places() {
    let user = "[action.\"user.x\".impl]\nlinux = { chord = \"ctrl+y\" }\n\
                [[action.\"user.x\".scoped]]\nscope = [\"group:mine\", \"app:other\"]\n\
                impl.linux = { chord = \"ctrl+m\" }\n[group.mine]\n\
                [app.here]\ngroups = [\"mine\"]\nmatch.linux = { class = [\"here\"] }\n\
                [app.other]\nmatch.linux = { class = [\"other\"] }\n\
                [bind]\n\"cmd+j\" = \"user.x\"\n";
    let out = on(Os::Linux, user);
    assert!(gets(&out, "cmd+j", ContextSel::Global).contains("[Ctrl+Y]"));
    for app in ["here", "other"] {
        assert!(gets(&out, "cmd+j", ContextSel::App(app.into())).contains("[Ctrl+M]"), "{app}");
    }
}

#[test]
fn keys_and_macros_of_a_row_follow_the_same_rule() {
    let row = |row: &str| format!("[bind]\n\"cmd+j\" = {{ {row} }}\n");
    let linux = |r| everywhere(Os::Linux, &row(r), "cmd+j");
    assert!(linux("send = \"windows:ctrl+e\"").contains("[Ctrl+E]"));
    assert!(linux("seq = [\"windows:ctrl+a\", \"windows:ctrl+c\"]").contains("[Ctrl+A, Ctrl+C]"));
    // Not in force: ⌘J does what it does without the row.
    for r in ["send = \"windows:win+e\"", "send = \"macos:cmd+e\"", "seq = [\"windows:win+a\"]"] {
        let out = on(Os::Linux, &row(r));
        assert!(gets(&out, "cmd+j", ContextSel::Global).starts_with("Native"), "{r}");
        assert!(out.diagnostics.iter().any(|d| d.code == "SH5007" && d.message.contains("Linux")), "{r}");
    }
    assert!(everywhere(Os::Windows, &row("send = \"linux:ctrl+e\""), "cmd+j").contains("[Ctrl+E]"));
}

#[test]
fn a_row_can_be_for_one_system_only() {
    let only = "[bind]\n\"cmd+j\" = { action = \"edit.find\", only = [\"windows\"] }\n\
                \"cmd+k\" = { action = \"edit.find\", only = [\"linux\"] }\n";
    let (win, lin) = (on(Os::Windows, only), on(Os::Linux, only));
    assert!(gets(&win, "cmd+j", ContextSel::Global).contains("[Ctrl+F]"));
    assert!(gets(&lin, "cmd+j", ContextSel::Global).starts_with("Native"));
    assert!(gets(&lin, "cmd+k", ContextSel::Global).contains("[Ctrl+F]"));

    let each = "[bind.\"cmd+j\"]\naction = \"edit.find\"\non.windows = { send = \"ctrl+q\" }\n\
                on.linux = { send = \"super+q\" }\n";
    assert!(everywhere(Os::Windows, each, "cmd+j").contains("[Ctrl+Q]"));
    assert!(everywhere(Os::Linux, each, "cmd+j").contains("[Super+Q]"));
    // Only a word about Linux: Windows does what the row says.
    let one = "[bind.\"cmd+j\"]\naction = \"edit.find\"\non.linux = { action = \"edit.undo\" }\n";
    assert!(everywhere(Os::Windows, one, "cmd+j").contains("[Ctrl+F]"));
    assert!(everywhere(Os::Linux, one, "cmd+j").contains("[Ctrl+Z]"));
}

#[test]
fn outside_windows_the_keyboard_map_needs_no_restart() {
    for os in [Os::Linux, Os::Macos] {
        for keyboard in ["apple", "pc"] {
            for shortcuts in ["mac", "windows"] {
                let user = format!("[profile]\nkeyboard = \"{keyboard}\"\nshortcuts = \"{shortcuts}\"\n");
                let out = on(os, &user);
                assert_eq!(out.config.host, os);
                assert_eq!(out.config.below_hook.gate, Gate::Open, "{os:?} {user}");
                assert!(out.keyboard.waiting.is_empty(), "{os:?} {user}");
                assert_eq!(out.keyboard.live_role, out.keyboard.desired_role, "{os:?} {user}");
                let loud = out.diagnostics.iter().filter(|d| d.severity > Severity::Info);
                assert_eq!(loud.map(|d| d.to_string()).collect::<Vec<_>>(), [""; 0], "{os:?} {user}");
            }
        }
    }
    let k = on(Os::Linux, "").config;
    assert_eq!(k.below_hook.os_key(Key::MetaLeft), Key::ControlRight, "⌘ is Ctrl to every app");
    let role = k.keyboard.role_of(Key::MetaLeft).unwrap();
    assert_eq!((role.role(), role.side()), (Role::Cmd, Side::Left));
}

#[test]
fn a_key_that_is_switched_off_is_known_to_the_program() {
    let off = "[keyboard.apple.remap]\nInsert = \"none\"\nCapsLock = \"Escape\"\n";
    let k = on(Os::Linux, off).config;
    assert_eq!(k.below_hook.disabled.iter().collect::<Vec<_>>(), [Key::Insert]);
    assert_eq!(k.below_hook.os_key(Key::CapsLock), Key::Escape);
}

#[test]
fn an_app_exists_only_where_it_has_a_name() {
    let user = "[app.a.match]\nwindows = { exe = [\"a.exe\"] }\n[app.b.match]\nlinux = { class = [\"b\"] }\n";
    let names = |os| on(os, user).contexts.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    let (win, lin) = (names(Os::Windows), names(Os::Linux));
    assert!(win.contains(&"a".into()) && !win.contains(&"b".into()));
    assert!(lin.contains(&"b".into()) && !lin.contains(&"a".into()));
}

/// A program of the same name may be another one, or need other keys.
#[test]
fn what_is_known_about_an_app_elsewhere_says_nothing_here() {
    // Built in as a terminal and as an editor, but not for Windows.
    let user = "[app.ghostty.match]\nwindows = { exe = [\"ghostty.exe\"] }\n\
                [app.cursor.match]\nwindows = { exe = [\"cursor.exe\"] }\n";
    let is_in = |os, app: &str| {
        let c = on(os, user).contexts.into_iter().find(|c| c.name == app).unwrap();
        (c.chain[1..].to_vec(), c.terminal)
    };
    for app in ["ghostty", "cursor"] {
        assert_eq!(is_in(Os::Windows, app), (vec!["global".to_string()], false), "{app}");
        assert!(is_in(Os::Linux, app).0.len() > 1, "{app}");
    }
    assert!(is_in(Os::Linux, "ghostty").1);
}
