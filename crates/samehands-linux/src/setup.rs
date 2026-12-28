//! Turning Same Hands on and off. On Linux it is two things of the user's own, and neither needs an
//! administrator: a service that runs the engine for as long as the desktop runs, and an extension of the
//! desktop.

use crate::bus::GNOME;
use crate::client::Engine;
use crate::shell::Shell;
use samehands_host::switch::{Mode, Power, Wanted};
use std::collections::HashMap;
use std::process::Command;
use std::time::{Duration, Instant};
use zbus::blocking::Connection;
use zbus::zvariant::OwnedValue;

pub const SERVICE: &str = "samehands.service";
pub const EXTENSION: &str = "samehands@samehands.github.io";
/// Where GNOME Shell answers questions about extensions.
const EXTENSIONS: &str = "org.gnome.Shell.Extensions";

/// What the desktop says about our extension.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Extension {
    /// The desktop is not GNOME, or does not answer.
    NoPlace,
    /// It does not know it yet: it looks for new ones when the user logs in.
    New,
    Off,
    On,
    /// It could not be started in this version of GNOME.
    Broken,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Facts {
    /// The settings ask for something that Linux does not do by itself.
    pub needed: bool,
    /// The service starts with the desktop.
    pub enabled: bool,
    /// What the engine says, and what it misses. `None` = it does not run.
    pub engine: Option<(Mode, String)>,
    pub extension: Extension,
}

impl Facts {
    /// Without a bus there is no desktop session.
    pub fn nothing(wanted: &Wanted) -> Facts {
        Facts { needed: wanted.anything(), enabled: false, engine: None, extension: Extension::NoPlace }
    }
}

pub fn power(f: &Facts) -> Power {
    let Some((mode, why)) = &f.engine else {
        return match (f.needed, f.enabled) {
            (false, _) => Power::NotNeeded,
            (true, false) => Power::Off,
            (true, true) => Power::NotRunning,
        };
    };
    let steps = |rival, restart| Power::Steps { install: false, rival, restart };
    match (why.as_str(), mode) {
        ("shell", _) if f.extension == Extension::New => steps(false, true),
        ("shell" | "rights" | "desktop", _) => Power::NotRunning,
        (_, Mode::Shadow) => steps(true, false),
        (_, Mode::Paused) => Power::Paused,
        // Inactive: somebody else's desktop is on the screen, or it is about to begin.
        (_, Mode::Active | Mode::Inactive) => Power::On,
    }
}

pub fn read_facts(bus: &Connection, wanted: &Wanted) -> Facts {
    let state = systemd(bus, "GetUnitFileState", &(SERVICE,)).and_then(|m| m.body().deserialize::<String>());
    Facts {
        needed: wanted.anything(),
        enabled: state.is_ok_and(|s| s == "enabled"),
        engine: Engine(bus.clone()).status(),
        extension: extension(bus),
    }
}

/// How the system calls itself, and whether Same Hands knows it.
pub fn computer(bus: Option<&Connection>) -> (String, &'static str) {
    system(&std::fs::read_to_string("/etc/os-release").unwrap_or_default(), bus.is_some_and(is_gnome))
}

/// Whether this desktop is GNOME. Its programs know from the start; a terminal from outside has to ask.
pub fn is_gnome(bus: &Connection) -> bool {
    let told = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.split(':').any(|d| d == "GNOME"));
    told || Shell(bus.clone()).is_here()
}

fn system(release: &str, gnome: bool) -> (String, &'static str) {
    let value = |key: &str| {
        let line = release.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='));
        line.unwrap_or_default().trim_matches('"')
    };
    let name = format!("{} {}", value("NAME"), value("VERSION_ID"));
    let name = if value("NAME").is_empty() { "Linux" } else { name.trim() };
    let version: Vec<u32> = value("VERSION_ID").split('.').filter_map(|n| n.parse().ok()).collect();
    let note = match value("ID") {
        _ if !gnome => "Detected, needs the GNOME desktop",
        "ubuntu" if version < vec![24, 4] => "Detected, too old",
        "ubuntu" if version <= vec![26, 4] => "Detected, supported",
        _ => "Detected, not tested",
    };
    (name.into(), note)
}

/// Run the engine now and whenever the desktop starts.
pub fn turn_on() -> Result<(), String> {
    let bus = connect()?;
    let known = turn_extension_on(&bus)?;
    systemd(&bus, "EnableUnitFiles", &([SERVICE].as_slice(), false, false)).map_err(said)?;
    run(bus, known)
}

/// Start the engine, or start it again, with what it needs in the desktop.
pub fn start() -> Result<(), String> {
    let bus = connect()?;
    let known = turn_extension_on(&bus)?;
    run(bus, known)
}

fn run(bus: Connection, known: Extension) -> Result<(), String> {
    systemd(&bus, "Reload", &()).map_err(said)?;
    // Forget that it ended too often, if it did.
    let _ = systemd(&bus, "ResetFailedUnit", &(SERVICE,));
    systemd(&bus, "RestartUnit", &(SERVICE, "replace")).map_err(said)?;
    let engine = Engine(bus);
    // It needs a moment to find the keyboards and the desktop, but a new extension comes only with the
    // next login.
    let ready = || engine.status().is_some_and(|(mode, _)| mode != Mode::Inactive || known == Extension::New);
    if !within(Duration::from_secs(5), ready) && engine.status().is_none() {
        return Err(format!("The engine did not start. The reason is in: journalctl --user -u {SERVICE}"));
    }
    Ok(())
}

/// See to it that our extension runs: now, or from the next login on if the desktop does not know it yet.
/// The result is what it was before.
pub fn turn_extension_on(bus: &Connection) -> Result<Extension, String> {
    let known = extension(bus);
    match known {
        Extension::NoPlace => return Err("Same Hands needs GNOME, Ubuntu's own desktop.".into()),
        Extension::Broken => return Err("Same Hands does not know this version of GNOME yet.".into()),
        Extension::On => return Ok(known),
        Extension::New | Extension::Off => {}
    }
    if extensions_are_off(bus) {
        let on = zbus::zvariant::Value::from(true);
        property(bus, "Set", &(EXTENSIONS, "UserExtensionsEnabled", on)).map_err(said)?;
    }
    if known == Extension::New {
        list(true)?;
        return Ok(known);
    }
    shell(bus, "EnableExtension", &(EXTENSION,)).map_err(said)?;
    if !within(Duration::from_secs(3), || extension(bus) == Extension::On) {
        return Err("GNOME did not start the Same Hands extension.".into());
    }
    Ok(known)
}

/// After a crash, GNOME turns off every extension that a user has added, and does not turn them on again.
pub fn extensions_are_off(bus: &Connection) -> bool {
    let on = property(bus, "Get", &(EXTENSIONS, "UserExtensionsEnabled"));
    on.and_then(|m| m.body().deserialize::<OwnedValue>()).is_ok_and(|v| bool::try_from(v) == Ok(false))
}

/// End the engine, now and for good. The user's shortcuts stay.
pub fn turn_off() -> Result<(), String> {
    let bus = connect()?;
    stop(&bus)?;
    systemd(&bus, "DisableUnitFiles", &([SERVICE].as_slice(), false)).map_err(said)?;
    match extension(&bus) {
        Extension::NoPlace => Ok(()),
        Extension::New => list(false),
        _ => shell(&bus, "DisableExtension", &(EXTENSION,)).map(drop).map_err(said),
    }
}

pub fn stop(bus: &Connection) -> Result<(), String> {
    match systemd(bus, "StopUnit", &(SERVICE, "replace")) {
        // It was never loaded.
        Err(zbus::Error::MethodError(name, ..)) if name.ends_with(".NoSuchUnit") => {}
        r => drop(r.map_err(said)?),
    }
    // One that was started by hand.
    let engine = Engine(bus.clone());
    within(Duration::from_secs(3), || engine.status().is_none());
    Ok(())
}

/// The bus, for things that take their time.
pub fn connect() -> Result<Connection, String> {
    let builder = zbus::blocking::connection::Builder::session();
    builder.and_then(|b| b.method_timeout(Duration::from_secs(20)).build()).map_err(said)
}

fn said(e: zbus::Error) -> String {
    match e {
        zbus::Error::MethodError(_, Some(text), _) => text,
        e => e.to_string(),
    }
}

fn systemd<B>(bus: &Connection, method: &str, body: &B) -> zbus::Result<zbus::Message>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let (name, path) = ("org.freedesktop.systemd1", "/org/freedesktop/systemd1");
    bus.call_method(Some(name), path, Some("org.freedesktop.systemd1.Manager"), method, body)
}

fn shell<B>(bus: &Connection, method: &str, body: &B) -> zbus::Result<zbus::Message>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    bus.call_method(Some(GNOME), "/org/gnome/Shell", Some(EXTENSIONS), method, body)
}

fn property<B>(bus: &Connection, method: &str, body: &B) -> zbus::Result<zbus::Message>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let properties = "org.freedesktop.DBus.Properties";
    bus.call_method(Some(GNOME), "/org/gnome/Shell", Some(properties), method, body)
}

pub fn extension(bus: &Connection) -> Extension {
    let info = shell(bus, "GetExtensionInfo", &(EXTENSION,));
    info.and_then(|m| m.body().deserialize()).map_or(Extension::NoPlace, |i| what(&i))
}

fn what(info: &HashMap<String, OwnedValue>) -> Extension {
    let state = info.get("state").and_then(|s| f64::try_from(s).ok());
    match state.map(|s| s as u32) {
        None => Extension::New,
        // On, and on its way there.
        Some(1 | 8) => Extension::On,
        // It has an error, or is made for other versions.
        Some(3 | 4) => Extension::Broken,
        Some(_) => Extension::Off,
    }
}

/// Put our extension on GNOME's list for the next login, or take it off.
fn list(on: bool) -> Result<(), String> {
    let gsettings = |args: &[&str]| -> Result<String, String> {
        let out = Command::new("gsettings").args(args).output().map_err(|e| format!("gsettings: {e}"))?;
        match out.status.success() {
            true => Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()),
            false => Err(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        }
    };
    // The second one is for those that came with the system, and it wins.
    for (key, add) in [("enabled-extensions", on), ("disabled-extensions", false)] {
        let before = gsettings(&["get", "org.gnome.shell", key])?;
        if let Some(after) = if add { with_ours(&before) } else { without_ours(&before) } {
            gsettings(&["set", "org.gnome.shell", key, &after])?;
        }
    }
    Ok(())
}

/// `None` = nothing to change.
fn with_ours(list: &str) -> Option<String> {
    let mut names = names(list);
    (!names.contains(&EXTENSION)).then(|| {
        names.push(EXTENSION);
        written(&names)
    })
}

fn without_ours(list: &str) -> Option<String> {
    let mut names = names(list);
    let before = names.len();
    names.retain(|n| *n != EXTENSION);
    (names.len() < before).then(|| written(&names))
}

/// `['a@b.c', 'd@e.f']`, or `@as []`.
fn names(list: &str) -> Vec<&str> {
    list.split('\'').skip(1).step_by(2).collect()
}

fn written(names: &[&str]) -> String {
    format!("[{}]", names.iter().map(|n| format!("'{n}'")).collect::<Vec<_>>().join(", "))
}

/// Wait until it is so, but not longer than `limit`.
fn within(limit: Duration, is_so: impl Fn() -> bool) -> bool {
    let end = Instant::now() + limit;
    while !is_so() {
        if Instant::now() >= end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(mode: Mode, why: &str) -> Option<(Mode, String)> {
        Some((mode, why.into()))
    }

    fn working() -> Facts {
        Facts { needed: true, enabled: true, engine: says(Mode::Active, ""), extension: Extension::On }
    }

    #[test]
    fn a_fresh_computer_is_off() {
        let fresh = Facts { enabled: false, engine: None, extension: Extension::New, ..working() };
        assert_eq!(power(&fresh), Power::Off);
        assert_eq!(power(&Facts { extension: Extension::NoPlace, ..fresh.clone() }), Power::Off);
        assert_eq!(power(&Facts { needed: false, ..fresh }), Power::NotNeeded);
    }

    #[test]
    fn on_needs_the_engines_word() {
        assert_eq!(power(&working()), Power::On);
        assert_eq!(power(&Facts { engine: says(Mode::Paused, ""), ..working() }), Power::Paused);
        for why in ["rights", "desktop"] {
            let f = Facts { engine: says(Mode::Inactive, why), ..working() };
            assert_eq!(power(&f), Power::NotRunning, "{why}");
        }
        // Started by hand, it is on until the user logs out.
        assert_eq!(power(&Facts { enabled: false, ..working() }), Power::On);
    }

    /// Nobody can see the window then; it is on again before anybody does.
    #[test]
    fn another_user_at_the_screen_changes_nothing() {
        assert_eq!(power(&Facts { engine: says(Mode::Inactive, "session"), ..working() }), Power::On);
    }

    #[test]
    fn a_new_extension_needs_one_login() {
        let login = Power::Steps { install: false, rival: false, restart: true };
        let f = Facts { engine: says(Mode::Inactive, "shell"), extension: Extension::New, ..working() };
        assert_eq!(power(&f), login);
        // An extension that is there but off is turned on without one.
        assert_eq!(power(&Facts { extension: Extension::Off, ..f.clone() }), Power::NotRunning);
        assert_eq!(power(&Facts { extension: Extension::Broken, ..f }), Power::NotRunning);
    }

    #[test]
    fn a_program_that_has_the_keyboard_is_in_the_way() {
        let f = Facts { engine: says(Mode::Shadow, "keyboard"), ..working() };
        assert_eq!(power(&f), Power::Steps { install: false, rival: true, restart: false });
    }

    #[test]
    fn a_closed_program_is_started_again() {
        let closed = Facts { engine: None, ..working() };
        assert_eq!(power(&closed), Power::NotRunning);
        assert_eq!(power(&Facts { needed: false, ..closed }), Power::NotNeeded);
    }

    #[test]
    fn the_desktop_says_what_an_extension_is() {
        for (state, want) in [
            (None, Extension::New),
            (Some(1.0), Extension::On),
            (Some(2.0), Extension::Off),
            (Some(3.0), Extension::Broken),
        ] {
            let info = state.into_iter().map(|s| ("state".to_string(), OwnedValue::from(s))).collect();
            assert_eq!(what(&info), want, "{state:?}");
        }
        // While it starts.
        let starting = HashMap::from([("state".to_string(), OwnedValue::from(8.0))]);
        assert_eq!(what(&starting), Extension::On);
    }

    #[test]
    fn our_name_joins_the_list_once() {
        for (before, after) in [
            ("@as []", Some("['samehands@samehands.github.io']")),
            ("['a@b.c', 'd@e.f']", Some("['a@b.c', 'd@e.f', 'samehands@samehands.github.io']")),
            ("['samehands@samehands.github.io', 'a@b.c']", None),
        ] {
            assert_eq!(with_ours(before).as_deref(), after, "{before}");
            let taken = without_ours(after.unwrap_or(before)).unwrap();
            assert!(!taken.contains(EXTENSION) && taken.contains("a@b.c") == before.contains("a@b.c"));
        }
        assert_eq!(without_ours("['a@b.c']"), None);
    }

    #[test]
    fn the_system_has_a_name() {
        let release =
            "PRETTY_NAME=\"Ubuntu 24.04.5 LTS\"\nNAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nID=ubuntu\n";
        assert_eq!(system(release, true), ("Ubuntu 24.04".into(), "Detected, supported"));
        assert_eq!(system(release, false).1, "Detected, needs the GNOME desktop");
        for (version, note) in [("22.04", "too old"), ("26.04", "supported"), ("26.10", "not tested")] {
            let name = format!("Ubuntu {version}");
            assert_eq!(
                system(&release.replace("24.04", version), true),
                (name, &*format!("Detected, {note}"))
            );
        }
        let other = "NAME=\"Fedora Linux\"\nVERSION_ID=43\nID=fedora\n";
        assert_eq!(system(other, true), ("Fedora Linux 43".into(), "Detected, not tested"));
        assert_eq!(system("", true).0, "Linux");
    }
}
