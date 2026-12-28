//! The on/off switch of the settings window: what the settings ask of the computer, and how far it is.

use samehands_config::ScancodeMap;
use samehands_core::Convention;

/// What the engine says it is doing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Shortcuts are translated.
    Active,
    /// Another program changes the same keys: every key passes.
    Shadow,
    Paused,
    /// Something it needs is missing (on Windows, the keyboard map): every key passes.
    Inactive,
}

impl Mode {
    pub const ALL: [(Mode, &'static str); 4] = [
        (Mode::Active, "active"),
        (Mode::Shadow, "shadow"),
        (Mode::Paused, "paused"),
        (Mode::Inactive, "inactive"),
    ];

    /// How one program tells another.
    pub fn name(self) -> &'static str {
        Mode::ALL.iter().find(|(m, _)| *m == self).map_or("", |(_, n)| n)
    }

    pub fn from_name(name: &str) -> Option<Mode> {
        Mode::ALL.iter().find(|(_, n)| *n == name).map(|(m, _)| *m)
    }
}

/// What the settings ask of this computer.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct Wanted {
    pub map: ScancodeMap,
    /// The engine makes other shortcuts out of the user's.
    pub translate: bool,
}

impl Wanted {
    /// `map` = the keyboard map of the settings, `translate` = whether the user's shortcuts are those of
    /// another system.
    pub fn new(map: &ScancodeMap, translate: bool) -> Wanted {
        Wanted { map: map.clone(), translate }
    }

    /// The settings ask for something that the computer does not do by itself.
    pub fn anything(&self) -> bool {
        *self != Wanted::default()
    }
}

/// Whether the shortcuts of `habits` have to be translated on `host`.
pub fn translates(habits: Convention, host: samehands_core::Os) -> bool {
    habits != host.shortcuts()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Power {
    Off,
    /// Off, and nothing would be different if it were on.
    NotNeeded,
    /// On its way to what the settings ask for. `true` = still to do.
    Steps {
        install: bool,
        /// Another program is in the way (on Windows, PowerToys Keyboard Manager).
        rival: bool,
        /// The computer starts again; on Linux, the user logs in again.
        restart: bool,
    },
    On,
    Paused,
    /// Turned off; Windows uses the old keyboard map until it restarts.
    OffAfterRestart,
    /// It is set up, but it was closed, or it does not answer.
    NotRunning,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_have_names() {
        for (m, _) in Mode::ALL {
            assert_eq!(Mode::from_name(m.name()), Some(m));
        }
        for t in ["", "Active", "activex"] {
            assert_eq!(Mode::from_name(t), None);
        }
    }
}
