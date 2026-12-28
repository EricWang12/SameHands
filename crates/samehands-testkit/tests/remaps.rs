//! Keys that the user turned into other keys. Shortcuts see what they are now, and the keys they were
//! made into are still themselves.

use samehands_core::Os;
use samehands_testkit::{Harness, config_on};

fn with(os: Os, remap: &str) -> Harness {
    Harness::new(config_on(os, &format!("version = 1\n[keyboard.apple.remap]\n{remap}\n")))
}

#[test]
fn caps_lock_as_escape() {
    for (os, force_quit) in [(Os::Windows, "Ctrl+Shift+Escape"), (Os::Linux, "Call(TaskManager)")] {
        for key in ["CapsLock", "Escape"] {
            let mut h = with(os, "CapsLock = \"Escape\"");
            assert_eq!(h.chord(&["AltLeft", "MetaLeft", key]), [force_quit], "{os:?}: {key}");
            assert_eq!(h.chord(&["MetaLeft", key]), ["Escape"], "{os:?}: {key} closes what is in front");
            h.run(&format!("v ShiftLeft v ShiftRight v {key} ^ {key} ^ ShiftRight ^ ShiftLeft"));
            assert!(h.os.render().contains("Mask"), "{os:?}: the emergency keys work with {key}");
            h.assert_all_up();
        }
    }
}

#[test]
fn caps_lock_as_control() {
    for os in [Os::Windows, Os::Linux] {
        for key in ["CapsLock", "ControlLeft"] {
            let mut h = with(os, "CapsLock = \"ControlLeft\"");
            assert_eq!(h.chord(&[key, "KeyA"]), ["Home"], "{os:?}: {key}");
            assert_eq!(h.chord(&["MetaLeft", "KeyC"]), ["Ctrl+C"], "{os:?}");
            h.assert_all_up();
        }
    }
}

#[test]
fn two_keys_that_changed_places() {
    for os in [Os::Windows, Os::Linux] {
        let mut h = with(os, "CapsLock = \"Escape\"\nEscape = \"CapsLock\"");
        assert_eq!(h.chord(&["MetaLeft", "CapsLock"]), ["Escape"], "{os:?}");
        assert_eq!(h.chord(&["Escape"]), ["CapsLock"], "{os:?}");
    }
}
