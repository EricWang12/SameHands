//! Invariant property tests over random physical streams.
//! QA-I1: no stuck keys at quiescence. QA-I2: balanced synthetics. QA-I6: determinism.
//! Plus: the engine's own OS model never drifts from the folded output.

use proptest::prelude::*;
use samehands_core::{Control, Key, Os, RunMode};
use samehands_testkit::Harness;

const KEYS: &[Key] = &[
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
    Key::KeyV,
    Key::KeyZ,
    Key::KeyM,
    Key::Tab,
    Key::Space,
    Key::ArrowLeft,
    Key::Escape,
    Key::Backspace,
    Key::Backquote,
    Key::Digit4,
    Key::F17,
    Key::F19,
    Key::NumLock,
];

const APPS: &[(&str, &str)] = &[
    ("notepad.exe", "Notepad"),
    ("WindowsTerminal.exe", "CASCADIA_HOSTING_WINDOW_CLASS"),
    ("chrome.exe", "Chrome_WidgetWin_1"),
    ("explorer.exe", "CabinetWClass"),
    ("mstsc.exe", "TscShellContainerClass"),
    ("Code.exe", "Chrome_WidgetWin_1"),
];

const LINUX_APPS: &[(&str, &str)] = &[
    ("gnome-text-editor", "org.gnome.texteditor"),
    ("ptyxis", "org.gnome.ptyxis"),
    ("chrome", "google-chrome"),
    ("nautilus", "org.gnome.nautilus"),
    ("remmina", "org.remmina.remmina"),
    ("code", "code"),
];

#[derive(Clone, Debug)]
enum Step {
    Key(usize),
    Focus(usize),
    TogglePause,
    HardRelease,
    Tick(u64),
    Reload,
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        12 => (0..KEYS.len()).prop_map(Step::Key),
        1 => (0..APPS.len()).prop_map(Step::Focus),
        1 => Just(Step::TogglePause),
        1 => Just(Step::HardRelease),
        1 => (0u64..40_000).prop_map(Step::Tick),
        1 => Just(Step::Reload),
    ]
}

const LEFT_ONLY: &str =
    "[keyboard.apple.roles.mac]\nMetaRight = \"none\"\nAltRight = \"none\"\nControlRight = \"none\"\n";

const HELD_BACK: &str = "[keyboard.apple.policy]\noption = \"lazy\"\n";

/// On Linux; Mac shortcuts on the left only; Option alone held back from the system.
type Setup = (bool, bool, bool);

fn system(setup: Setup) -> Os {
    if setup.0 { Os::Linux } else { Os::Windows }
}

fn settings(setup: Setup) -> String {
    let (_, left_only, held_back) = setup;
    let part = |on: bool, text: &'static str| if on { text } else { "" };
    let (sides, option) = (part(left_only, LEFT_ONLY), part(held_back, HELD_BACK));
    format!("{}\n{sides}{option}", samehands_config::builtin::starter(system(setup)))
}

fn run(steps: &[Step], release_order: &[usize], setup: Setup) -> Harness {
    let cfg = samehands_testkit::config_on(system(setup), &settings(setup));
    let apps = if system(setup) == Os::Linux { LINUX_APPS } else { APPS };
    let mut h = Harness::new(cfg.clone());
    let mut held = vec![false; KEYS.len()];
    for s in steps {
        match s {
            Step::Key(i) => {
                // Toggle: press if up, release if down; sometimes an autorepeat.
                if held[*i] && (*i % 3 == 0) {
                    h.phys_key(KEYS[*i], false); // autorepeat
                    h.phys_key(KEYS[*i], true);
                    held[*i] = false;
                } else if held[*i] {
                    h.phys_key(KEYS[*i], true);
                    held[*i] = false;
                } else {
                    h.phys_key(KEYS[*i], false);
                    held[*i] = true;
                }
            }
            Step::Focus(a) => h.focus_exe(apps[*a].0, apps[*a].1),
            Step::TogglePause => h.control(Control::TogglePause),
            Step::HardRelease => h.control(Control::HardRelease),
            Step::Tick(dt) => {
                h.t += dt;
                let t = h.t;
                h.control(Control::Tick { now_ms: t });
            }
            Step::Reload => {
                h.set_config(cfg.clone());
            }
        }
        h.assert_engine_model_matches();
    }
    // Quiescence: release everything still held, in a random order.
    let mut order: Vec<usize> = (0..KEYS.len()).filter(|i| held[*i]).collect();
    for (n, r) in release_order.iter().enumerate() {
        if order.len() > 1 {
            let a = n % order.len();
            let b = r % order.len();
            order.swap(a, b);
        }
    }
    for i in order {
        h.phys_key(KEYS[i], true);
        h.assert_engine_model_matches();
    }
    h.t += 5_000;
    let t = h.t;
    h.control(Control::Tick { now_ms: t });
    h
}

proptest! {
    #![proptest_config(ProptestConfig {
        // 256 locally (debug builds are slow); CI and nightly raise it with PROPTEST_CASES.
        cases: std::env::var("PROPTEST_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(256),
        .. ProptestConfig::default()
    })]

    #[test]
    fn no_stuck_keys(steps in prop::collection::vec(step(), 1..60), order in prop::collection::vec(0usize..32, 0..8), setup: (bool, bool, bool)) {
        let h = run(&steps, &order, setup);
        h.assert_all_up();
    }

    #[test]
    fn deterministic(steps in prop::collection::vec(step(), 1..40), setup: (bool, bool, bool)) {
        let a = run(&steps, &[], setup);
        let b = run(&steps, &[], setup);
        prop_assert_eq!(a.os.render(), b.os.render());
    }

    #[test]
    fn paused_output_equals_input(keys in prop::collection::vec(0..KEYS.len(), 1..30)) {
        let mut h = Harness::default_map();
        h.control(Control::SetRunMode(RunMode::Paused(1)));
        let mut held = vec![false; KEYS.len()];
        let mut expect = Vec::new();
        for i in keys {
            let up = held[i];
            held[i] = !held[i];
            h.phys_key(KEYS[i], up);
            let os = h.cfg.below_hook.os_key(KEYS[i]);
            expect.push(format!("={}{}", samehands_testkit::short(os), if up { "↑" } else { "↓" }));
        }
        let got = h.os.render();
        // The panic chord may fire while paused; skip those streams.
        prop_assume!(!got.contains("Mask"));
        prop_assert_eq!(got, expect.join(" "));
    }
}
