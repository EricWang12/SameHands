//! Two keyboards at once: Windows and a Mac give their keys to Same Hands as one stream, in which the same key
//! can go down twice and come up twice, and in which one keyboard can go away with its keys down.

use proptest::prelude::*;
use samehands_core::{Control, EngineEvent, Key, Os};
use samehands_testkit::Harness;

const KEYS: [Key; 14] = [
    Key::MetaLeft,
    Key::MetaRight,
    Key::AltLeft,
    Key::AltRight,
    Key::ControlLeft,
    Key::ControlRight,
    Key::ShiftLeft,
    Key::ShiftRight,
    Key::KeyC,
    Key::KeyQ,
    Key::Tab,
    Key::Space,
    Key::ArrowLeft,
    Key::Backspace,
];

const SETTINGS: [(&str, &str); 4] =
    [("apple", "mac"), ("pc", "mac"), ("apple", "windows"), ("pc", "windows")];

fn harness(os: Os, (keyboard, shortcuts): (&str, &str)) -> Harness {
    let user =
        format!("version = 1\n[profile]\nkeyboard = \"{keyboard}\"\nshortcuts = \"{shortcuts}\"\n[bind]\n");
    Harness::new(samehands_testkit::config_on(os, &user))
}

#[derive(Clone, Debug)]
enum Step {
    /// On one of the two: press the key, or let go of it if it is down there.
    Key(usize, usize),
    /// A held key repeats.
    Repeat(usize, usize),
    /// Unplugged, asleep or switched to another computer. Whoever notices asks for a hard release.
    Gone(usize),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        12 => (0..2usize, 0..KEYS.len()).prop_map(|(k, i)| Step::Key(k, i)),
        3 => (0..2usize, 0..KEYS.len()).prop_map(|(k, i)| Step::Repeat(k, i)),
        1 => (0..2usize).prop_map(Step::Gone),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(256),
        .. ProptestConfig::default()
    })]

    #[test]
    fn nothing_stays_down(steps in prop::collection::vec(step(), 1..60), os in 0..3usize, setting in 0..4usize) {
        let mut h = harness(Os::ALL[os], SETTINGS[setting]);
        let mut held = [[false; KEYS.len()]; 2];
        for s in steps {
            match s {
                Step::Key(k, i) => {
                    h.phys_key(KEYS[i], held[k][i]);
                    held[k][i] = !held[k][i];
                }
                Step::Repeat(k, i) if held[k][i] => h.phys_key(KEYS[i], false),
                Step::Repeat(..) => {}
                Step::Gone(k) => {
                    held[k] = [false; KEYS.len()];
                    h.control(Control::HardRelease);
                }
            }
            h.assert_engine_model_matches();
        }
        for (k, i) in (0..2).flat_map(|k| (0..KEYS.len()).map(move |i| (k, i))) {
            if held[k][i] {
                h.phys_key(KEYS[i], true);
                h.assert_engine_model_matches();
            }
        }
        h.t += 5_000;
        let now_ms = h.t;
        h.control(Control::Tick { now_ms });
        h.assert_all_up();

        // And the next shortcut is an ordinary one, whatever was lost before.
        let fresh = harness(Os::ALL[os], SETTINGS[setting]).chord(&["MetaLeft", "KeyC"]);
        prop_assert_eq!(h.chord(&["MetaLeft", "KeyC"]), fresh);
    }
}

/// The hand that holds ⌘ may be on the laptop, and the one that presses C on the desk.
#[test]
fn a_shortcut_can_be_pressed_on_both_together() {
    for (os, copy) in [(Os::Windows, "Ctrl+C"), (Os::Linux, "Ctrl+C")] {
        let mut h = harness(os, ("apple", "mac"));
        assert_eq!(h.chord(&["MetaLeft", "KeyC"]), [copy], "{os:?}");
        // ⌘ is down on both, and one of them lets go first.
        h.run("v MetaLeft v MetaLeft v KeyC ^ KeyC ^ MetaLeft");
        h.run("^ MetaLeft");
        h.assert_all_up();
        // A letter is down on both.
        h.run("v KeyQ v KeyQ ^ KeyQ ^ KeyQ");
        h.assert_all_up();
        assert_eq!(h.chord(&["MetaLeft", "KeyC"]), [copy], "{os:?}");
    }
}

/// "Mac keyboard" is the choice for someone who also has a Windows keyboard: its left Windows key is ⌘ and
/// its Alt key ⌥, and the keys that only it has stay what they are.
#[test]
fn one_choice_does_for_a_mac_and_a_windows_keyboard() {
    for keyboard in ["apple", "pc"] {
        let user = format!(
            "version = 1\n[profile]\nkeyboard = \"{keyboard}\"\n[keyboard.pc.roles.mac]\nMetaLeft = \"lcmd\"\nAltLeft = \"lopt\"\n"
        );
        let mut h = Harness::new(samehands_testkit::config_on(Os::Windows, &user));
        assert_eq!(h.chord(&["MetaLeft", "KeyC"]), ["Ctrl+C"], "{keyboard}: ⌘, or the Windows key");
        assert_eq!(h.chord(&["AltLeft", "ArrowLeft"]), ["Ctrl+Left"], "{keyboard}: ⌥, or Alt");
        // Both keyboards in one shortcut, and the right side of the Windows keyboard.
        assert_eq!(h.chord(&["MetaRight", "KeyE"]), ["Win+E"], "{keyboard}");
        assert_eq!(h.chord(&["ShiftLeft", "MetaLeft", "KeyZ"]), h.chord(&["ShiftRight", "MetaLeft", "KeyZ"]));
        h.assert_all_up();
    }
}

/// The way out works with a Shift key of each keyboard, or with both of one, and while a key is held on the
/// other.
#[test]
fn the_way_out_works_across_keyboards() {
    for (os, setting) in [Os::Windows, Os::Linux].into_iter().flat_map(|os| SETTINGS.map(|s| (os, s))) {
        for held in ["", "v KeyC ", "v MetaLeft ", "v ShiftLeft "] {
            let mut h = harness(os, setting);
            h.run(&format!("{held}v ShiftLeft v ShiftRight v Escape ^ Escape"));
            assert_eq!(h.engine.pop_event(), Some(EngineEvent::PanicReset), "{os:?}, {setting:?}, {held}");
            h.assert_all_up();
        }
    }
}
