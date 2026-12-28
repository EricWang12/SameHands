//! Is Same Hands on? The one place that turns facts about this PC into the on/off switch of the
//! settings app. "On" needs the engine's own word for it, not just a running process.

use crate::engine_state::{self, Mode};
use crate::scancode_map::{self, MapState};
use crate::{coexist, paths, task};
pub use samehands_host::switch::{Power, Wanted};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Facts {
    /// The settings ask for something that Windows does not do by itself.
    pub needed: bool,
    /// Same Hands starts at logon.
    pub installed: bool,
    pub running: bool,
    pub engine: Option<Mode>,
    pub map: MapState,
    /// The registry holds the keyboard map the settings ask for (none, if they need none).
    pub map_written: bool,
    /// PowerToys Keyboard Manager is on and in the way.
    pub powertoys: bool,
}

pub fn power(f: &Facts) -> Power {
    // Neither installed nor half of it: a keyboard map that is needed, or one that is left over.
    if !f.installed && f.needed != f.map_written {
        return match f.map {
            MapState::RemovalPending => Power::OffAfterRestart,
            _ if f.needed => Power::Off,
            _ => Power::NotNeeded,
        };
    }
    let install = !f.installed || !f.map_written;
    // Starting it is enough, even if a changed key goes on waiting for a Restart.
    if f.needed && !install && !f.running {
        return Power::NotRunning;
    }
    let restart = !f.map_written || matches!(f.map, MapState::PendingReboot | MapState::RemovalPending);
    if install || f.powertoys || restart {
        return Power::Steps { install, rival: f.powertoys, restart };
    }
    match f.engine {
        Some(Mode::Active) if f.running => Power::On,
        Some(Mode::Paused) if f.running => Power::Paused,
        _ => Power::NotRunning,
    }
}

/// Read the facts. Takes up to a few hundred milliseconds (it may ask the Task Scheduler), so call it
/// off the UI thread.
pub fn read_facts(wanted: &Wanted) -> Facts {
    let running = coexist::process_running("samehandsd.exe");
    let copied = paths::install_dir().join("samehandsd.exe").exists();
    let map = scancode_map::status();
    Facts {
        needed: wanted.anything(),
        installed: copied && (running || task::query().is_some()),
        running,
        engine: engine_state::read(),
        map: map.state,
        map_written: scancode_map::is_written(&wanted.map, map.registry.as_ref(), map.journal.as_ref()),
        powertoys: match wanted.translate {
            true => coexist::powertoys_kbm_active(),
            false => coexist::powertoys_kbm_changes(&wanted.map),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_config::{MapEntry, ScancodeMap};
    use samehands_core::Os;
    use samehands_host::switch::translates;

    const WORKING: Facts = Facts {
        needed: true,
        installed: true,
        running: true,
        engine: Some(Mode::Active),
        map: MapState::Active,
        map_written: true,
        powertoys: false,
    };
    const NOTHING: Facts = Facts {
        needed: true,
        installed: false,
        running: false,
        engine: None,
        map: MapState::NotInstalled,
        map_written: false,
        powertoys: true,
    };

    #[test]
    fn a_fresh_pc_is_off() {
        assert_eq!(power(&NOTHING), Power::Off);
        // Someone else's map (Caps Lock as Control) is not ours.
        assert_eq!(power(&Facts { map: MapState::Active, ..NOTHING }), Power::Off);
    }

    #[test]
    fn the_steps_clear_one_by_one() {
        let mut f =
            Facts { engine: Some(Mode::Inactive), map: MapState::PendingReboot, powertoys: true, ..WORKING };
        assert_eq!(power(&f), Power::Steps { install: false, rival: true, restart: true });
        f.powertoys = false;
        assert_eq!(power(&f), Power::Steps { install: false, rival: false, restart: true });
        f.map = MapState::Active;
        f.engine = Some(Mode::Active);
        assert_eq!(power(&f), Power::On);
    }

    #[test]
    fn on_needs_the_engines_word() {
        assert_eq!(power(&WORKING), Power::On);
        for engine in [None, Some(Mode::Shadow), Some(Mode::Inactive)] {
            assert_eq!(power(&Facts { engine, ..WORKING }), Power::NotRunning, "{engine:?}");
        }
        assert_eq!(power(&Facts { running: false, ..WORKING }), Power::NotRunning);
        assert_eq!(power(&Facts { engine: Some(Mode::Paused), ..WORKING }), Power::Paused);
    }

    /// Closed from the tray: the PC need not restart for it, whatever else waits for a Restart.
    #[test]
    fn a_closed_program_is_started_before_any_other_step() {
        let closed = Facts { running: false, engine: None, ..WORKING };
        for map in [MapState::Active, MapState::PendingReboot] {
            for powertoys in [false, true] {
                assert_eq!(
                    power(&Facts { map, powertoys, ..closed }),
                    Power::NotRunning,
                    "{map:?} {powertoys}"
                );
            }
        }
        // Whoever writes another keyboard map starts the program too.
        let changed = Facts { map_written: false, ..closed };
        assert_eq!(power(&changed), Power::Steps { install: true, rival: false, restart: true });
        // Without a need for it, only the old keyboard map has to go.
        let leaving = Facts { needed: false, map: MapState::RemovalPending, ..closed };
        assert_eq!(power(&leaving), Power::Steps { install: false, rival: false, restart: true });
    }

    #[test]
    fn powertoys_switched_on_again_is_a_step_to_do() {
        let f = Facts { powertoys: true, engine: Some(Mode::Shadow), ..WORKING };
        assert_eq!(power(&f), Power::Steps { install: false, rival: true, restart: false });
    }

    #[test]
    fn another_windows_key_needs_the_first_and_last_step_again() {
        let f = Facts { map_written: false, ..WORKING };
        assert_eq!(power(&f), Power::Steps { install: true, rival: false, restart: true });
    }

    #[test]
    fn half_an_installation_is_not_off() {
        let f = Facts { map_written: true, map: MapState::Active, powertoys: false, ..NOTHING };
        assert_eq!(power(&f), Power::Steps { install: true, rival: false, restart: false });
    }

    #[test]
    fn turned_off_waits_for_the_restart() {
        assert_eq!(power(&Facts { map: MapState::RemovalPending, ..NOTHING }), Power::OffAfterRestart);
    }

    /// A Windows keyboard and Windows shortcuts: a PC without Same Hands is as it should be.
    #[test]
    fn a_pc_that_needs_nothing_is_left_alone() {
        let fresh = Facts { needed: false, map_written: true, powertoys: false, ..NOTHING };
        assert_eq!(power(&fresh), Power::NotNeeded);
        // Someone else's map is their own affair.
        assert_eq!(power(&Facts { map: MapState::Active, ..fresh }), Power::NotNeeded);
        // Turned off just now: the old keyboard map still works.
        assert_eq!(power(&Facts { map: MapState::RemovalPending, ..fresh }), Power::OffAfterRestart);
        // The rest of a broken installation: only a map of ours, which has to go.
        let left = Facts { map: MapState::Active, map_written: false, ..fresh };
        assert_eq!(power(&left), Power::Steps { install: true, rival: false, restart: true });
    }

    /// The same choice where Same Hands is at work: its keyboard map goes, then nothing is left to do.
    #[test]
    fn choosing_what_needs_nothing_takes_the_old_map_out() {
        let mut f = Facts { needed: false, map_written: false, ..WORKING };
        assert_eq!(power(&f), Power::Steps { install: true, rival: false, restart: true });
        (f.map_written, f.map) = (true, MapState::RemovalPending);
        assert_eq!(power(&f), Power::Steps { install: false, rival: false, restart: true });
        // After the Restart there is no map, or the one from before Same Hands.
        for map in [MapState::NotInstalled, MapState::Active] {
            f.map = map;
            assert_eq!(power(&f), Power::On, "{map:?}");
        }
    }

    /// Read-only: it must work on any PC, whatever state that is in.
    #[test]
    fn facts_can_be_read() {
        let f = read_facts(&Wanted::default());
        assert!(!f.needed && !f.powertoys, "{f:?}");
        let caps_as_ctrl = MapEntry { from: 0x003A, to: 0x001D };
        let f = read_facts(&Wanted { map: ScancodeMap { entries: vec![caps_as_ctrl] }, translate: true });
        assert!(f.needed);
        let _ = power(&f);
    }

    #[test]
    fn what_the_settings_ask_for() {
        let of = |text: &str| {
            let lib = samehands_config::shortcuts::library(text, Os::Windows);
            Wanted::new(&lib.map, translates(lib.habits, Os::Windows))
        };
        let mac = of("version = 1\n");
        assert!(mac.translate && !mac.map.is_empty());
        let windows = of("version = 1\n[profile]\nshortcuts = \"windows\"\n");
        assert!(!windows.translate && !windows.map.is_empty(), "the keys change places, and that is all");
        let nothing = of("version = 1\n[profile]\nshortcuts = \"windows\"\nkeyboard = \"pc\"\n");
        assert_eq!(nothing, Wanted::default());
    }
}
