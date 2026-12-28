//! The `input` suite's scenarios: golden key streams from the testkit that are context-free or whose
//! context exists in the sandbox (the driver's own window → global, `notepad.exe`, `explorer.exe`).
//!
//! The expected visible stream is computed from the real engine through `samehands_testkit::Harness`,
//! so there is one source of truth: the same config and DSL that the goldens use also drive the
//! sandbox injection. Scenarios that would move a file, lock the session, sleep the machine or open
//! shell UI are deliberately left out of this suite (the `windows` and `safety` suites cover the
//! side-effecting behaviour under controlled conditions).

use samehands_core::EngineConfig;
use samehands_testkit::Harness;
use std::sync::Arc;

/// One input scenario.
#[derive(Clone, Copy, Debug)]
pub struct Scenario {
    pub name: &'static str,
    /// A testkit DSL stream (`v`/`^`/`r`/`wait`).
    pub stream: &'static str,
    /// The window to focus first, as `(exe, class)`; `None` means the driver's own window (global).
    pub focus: Option<(&'static str, &'static str)>,
}

/// The compiled config the driver injects against and the harness predicts from: built-in data plus
/// the starter file, with the default Scancode Map active (what the e2e daemon assumes).
pub fn scenario_config() -> Arc<EngineConfig> {
    samehands_testkit::config(Some(samehands_config::builtin::STARTER), true)
}

/// The `input` suite.
pub fn input_scenarios() -> Vec<Scenario> {
    vec![
        Scenario { name: "cmd_c_is_native", stream: "v MetaLeft v KeyC ^ KeyC ^ MetaLeft", focus: None },
        Scenario {
            name: "cmd_left_is_home",
            stream: "v MetaLeft v ArrowLeft ^ ArrowLeft ^ MetaLeft",
            focus: None,
        },
        Scenario {
            name: "opt_left_is_ctrl_left",
            stream: "v AltLeft v ArrowLeft ^ ArrowLeft ^ AltLeft",
            focus: None,
        },
        Scenario {
            name: "opt_shift_right_selects_word",
            stream: "v AltLeft v ShiftLeft v ArrowRight ^ ArrowRight ^ ShiftLeft ^ AltLeft",
            focus: None,
        },
        Scenario { name: "unbound_option_is_alt", stream: "v AltLeft v KeyF ^ KeyF ^ AltLeft", focus: None },
        Scenario { name: "option_alone_reaches_windows", stream: "v AltLeft ^ AltLeft", focus: None },
        Scenario {
            name: "autorepeat_replays",
            stream: "v AltLeft v Backspace r Backspace ^ Backspace ^ AltLeft",
            focus: None,
        },
        Scenario {
            name: "cmd_c_in_notepad",
            stream: "v MetaLeft v KeyC ^ KeyC ^ MetaLeft",
            focus: Some(("notepad.exe", "Notepad")),
        },
        Scenario {
            name: "explorer_cmd_d_is_swallowed",
            stream: "v MetaLeft v KeyD ^ KeyD ^ MetaLeft",
            focus: Some(("explorer.exe", "CabinetWClass")),
        },
        Scenario {
            name: "explorer_cmd_up_is_alt_up",
            stream: "v MetaLeft v ArrowUp ^ ArrowUp ^ MetaLeft",
            focus: Some(("explorer.exe", "CabinetWClass")),
        },
    ]
}

/// The visible stream (Calls and Notify dropped) the engine predicts for a scenario.
pub fn expected_visible(s: &Scenario) -> String {
    let mut h = Harness::default_map();
    if let Some((exe, class)) = s.focus {
        h.focus_exe(exe, class);
    }
    let raw = h.run(s.stream);
    crate::render::strip_invisible(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenarios_reproduce_the_goldens() {
        let by = |name: &str| {
            let s = input_scenarios().into_iter().find(|s| s.name == name).unwrap();
            expected_visible(&s)
        };
        assert_eq!(by("cmd_c_is_native"), "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
        assert_eq!(by("cmd_left_is_home"), "=RCtrl↓ -RCtrl↑ +Home↓ -Home↑ +RCtrl↓ Mask =RCtrl↑");
        assert_eq!(
            by("opt_left_is_ctrl_left"),
            "=LAlt↓ Mask -LAlt↑ +LCtrl↓ +Left↓ -Left↑ -LCtrl↑ +LAlt↓ Mask =LAlt↑"
        );
        assert_eq!(
            by("opt_shift_right_selects_word"),
            "=LAlt↓ =LShift↓ Mask -LAlt↑ +LCtrl↓ +Right↓ -Right↑ -LCtrl↑ +LAlt↓ Mask =LShift↑ =LAlt↑"
        );
        assert_eq!(by("unbound_option_is_alt"), "=LAlt↓ =F↓ =F↑ =LAlt↑");
        assert_eq!(by("option_alone_reaches_windows"), "=LAlt↓ =LAlt↑");
        assert_eq!(
            by("autorepeat_replays"),
            "=LAlt↓ Mask -LAlt↑ +LCtrl↓ +Backspace↓ -Backspace↑ -LCtrl↑ +LAlt↓ Mask -LAlt↑ +LCtrl↓ +Backspace↓ \
             -Backspace↑ -LCtrl↑ +LAlt↓ Mask =LAlt↑"
        );
        assert_eq!(by("cmd_c_in_notepad"), "=RCtrl↓ =C↓ =C↑ =RCtrl↑");
        assert_eq!(by("explorer_cmd_d_is_swallowed"), "=RCtrl↓ =RCtrl↑");
        assert!(by("explorer_cmd_up_is_alt_up").contains("+LAlt↓ +Up↓ -Up↑ -LAlt↑"));
    }

    #[test]
    fn every_scenario_stream_parses() {
        for s in input_scenarios() {
            // Panics on a bad token; also exercises the shared DSL parser.
            let steps = samehands_testkit::parse_stream(s.stream);
            assert!(!steps.is_empty(), "{}", s.name);
        }
    }

    #[test]
    fn no_input_scenario_has_a_dangerous_side_effect() {
        // Locking, sleeping and app-window ops do not belong in the input suite.
        for s in input_scenarios() {
            let mut h = Harness::default_map();
            if let Some((exe, class)) = s.focus {
                h.focus_exe(exe, class);
            }
            let raw = h.run(s.stream);
            for bad in ["Call(Lock", "Call(App", "Sleep"] {
                assert!(!raw.contains(bad), "{} produced {bad}: {raw}", s.name);
            }
        }
    }
}
