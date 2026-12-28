//! `[device."<maker>:<product>"]`: the keyboards Same Hands leaves alone.

use samehands_config::edit::{Op, apply};
use samehands_config::{
    AdvisoryFacts, CompileOutput, FileKind, HostFacts, Severity, SourceFile, builtin, compile, with_builtins,
};
use samehands_core::Os;

const DESK: &str = "1234:00ab";
/// Without a number of its maker, the system has only a name for it.
const LAPTOP: &str = "Keyboard of the laptop";
const NONE: [&str; 0] = [];

fn compiled(files: &[(FileKind, &str)], os: Os) -> CompileOutput {
    let files = files.iter().map(|(kind, text)| SourceFile::new("samehands.toml", *kind, *text)).collect();
    compile(&with_builtins(files), &HostFacts::on(os), &AdvisoryFacts::default(), 1, true)
}

fn on_linux(text: &str) -> CompileOutput {
    compiled(&[(FileKind::User, text)], Os::Linux)
}

/// What there is to say about the file, beside what the starter gets.
fn complaints(out: &CompileOutput) -> Vec<(&'static str, Severity)> {
    out.diagnostics.iter().filter(|d| d.message.contains("device")).map(|d| (d.code, d.severity)).collect()
}

fn turn(text: &str, id: &str, on: bool) -> String {
    apply(text, &[Op::Device { id: id.into(), name: "Desk keyboard".into(), on }], Os::Linux).unwrap()
}

#[test]
fn a_keyboard_can_be_left_alone() {
    let out = on_linux("version = 1\n[device.\"1234:00AB\"]\nname = \"Desk\"\nenabled = false\n");
    assert_eq!(complaints(&out), []);
    assert_eq!(out.left_out, ["1234:00AB"]);
    // Without a word about it, or with a yes, it counts.
    for text in ["", "[device.\"1234:00ab\"]\nname = \"Desk\"\n", "[device.\"1234:00ab\"]\nenabled = true\n"]
    {
        assert_eq!(on_linux(&format!("version = 1\n{text}")).left_out, NONE, "{text}");
    }
}

/// The settings may be the same on several computers, and one of them may differ.
#[test]
fn the_file_of_one_computer_has_the_last_word() {
    let (all, here) = (
        "version = 1\n[device.\"1234:00ab\"]\nenabled = false\n[device.\"Keyboard of the laptop\"]\nenabled = false\n",
        "version = 1\n[device.\"1234:00AB\"]\nenabled = true\n",
    );
    let out = compiled(&[(FileKind::User, all), (FileKind::Machine, here)], Os::Linux);
    assert_eq!(out.left_out, [LAPTOP]);
}

#[test]
fn a_mistake_leaves_no_keyboard_out() {
    for text in
        ["[device.\"1234:00ab\"]\nenabled = \"no\"\n", "[device]\n\"1234:00ab\" = false\n", "device = 3\n"]
    {
        let out = on_linux(&format!("version = 1\n{text}"));
        assert_eq!(complaints(&out), [("SH2001", Severity::Error)], "{text}: {:?}", out.diagnostics);
        assert_eq!(out.left_out, NONE, "{text}");
        assert!(out.rejected.is_empty(), "{text}");
    }
    let out = on_linux("version = 1\n[device.\"1234:00ab\"]\nenable = false\n");
    assert_eq!(complaints(&out), [("SH2002", Severity::Warning)]);
}

/// Windows and a Mac do not say in time which keyboard a key comes from.
#[test]
fn where_it_has_no_effect_the_file_check_says_so() {
    let text = "version = 1\n[device.\"1234:00ab\"]\nenabled = false\n";
    for os in [Os::Windows, Os::Macos] {
        let out = compiled(&[(FileKind::User, text)], os);
        assert_eq!(complaints(&out), [("SH6015", Severity::Info)], "{os:?}");
        assert_eq!(out.left_out, NONE, "{os:?}");
        let out = compiled(&[(FileKind::User, "version = 1\n[device.\"1234:00ab\"]\nname = \"Desk\"\n")], os);
        assert_eq!(complaints(&out), [], "{os:?}");
    }
}

#[test]
fn the_window_leaves_the_rest_of_the_file_as_it_is() {
    let noted = "version = 1\n\n# Not this one: my colleague uses it.\n[device.\"1234:00AB\"]\nenabled = false   # for now\n";
    let bare = "version = 1\n";
    for old in [builtin::starter(Os::Linux), bare] {
        let off = turn(old, DESK, false);
        assert!(off.starts_with(old), "{off}");
        assert!(
            off.ends_with("[device.\"1234:00ab\"]\nname = \"Desk keyboard\"\nenabled = false\n"),
            "{off}"
        );
        assert_eq!(on_linux(&off).left_out, [DESK]);
        assert_eq!((turn(&off, DESK, false), turn(&off, DESK, true)), (off.clone(), old.to_string()));
        assert_eq!(turn(old, DESK, true), old);
        // One keyboard more or less changes nothing for the others.
        let both = turn(&off, LAPTOP, false);
        assert_eq!(on_linux(&both).left_out, [DESK, LAPTOP]);
        assert_eq!(turn(&both, LAPTOP, true), off);
    }
    // However the user has spelled it.
    let on = turn(noted, DESK, true);
    assert!(on.contains("my colleague uses it") && on_linux(&on).left_out.is_empty(), "{on}");
    assert_eq!(on_linux(&turn(&on, DESK, false)).left_out, ["1234:00AB"]);
    assert_eq!(turn(noted, DESK, false), noted);
    let twice =
        "version = 1\n[device]\n\"1234:00ab\" = { enabled = false }\n\"1234:00AB\" = { enabled = false }\n";
    assert_eq!(on_linux(&turn(twice, DESK, true)).left_out, NONE);
}

/// What a later version, or the user, says about a keyboard is not lost when it is switched on again.
#[test]
fn other_settings_of_a_keyboard_stay() {
    let old = "version = 1\n[device.\"1234:00ab\"]\nname = \"Mine\"\nenabled = false\nlater = 1\n";
    let on = turn(old, DESK, true);
    assert_eq!(on, "version = 1\n[device.\"1234:00ab\"]\nname = \"Mine\"\nlater = 1\n");
    let off = turn(&on, DESK, false);
    assert!(off.contains("name = \"Mine\"") && !off.contains("Desk keyboard"), "{off}");
}
