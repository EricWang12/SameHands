//! The below-hook Scancode Map on this machine (design §4.7.3): registry value, journal, boot
//! time, demotion record -> map state and the compiler's `HostFacts`.

use crate::registry::{self, Hive};
use samehands_config::{HostFacts, ScancodeMap};
use serde::{Deserialize, Serialize};

pub const KEY_PATH: &str = r"SYSTEM\CurrentControlSet\Control\Keyboard Layout";
pub const VALUE: &str = "Scancode Map";

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Journal {
    /// The registry value before Same Hands first wrote it (hex), or null if there was none.
    pub original: Option<String>,
    /// The value Same Hands wrote (hex).
    pub applied: Option<String>,
    /// Unix seconds of the write.
    pub applied_at: Option<u64>,
    /// The map Windows used at that moment (hex) and goes on using until the next Restart.
    pub loaded: Option<String>,
    /// Unix seconds of a removal (the old map stays loaded until the next Restart).
    pub removed_at: Option<u64>,
    /// The map that was active when the removal was written.
    pub removed_map: Option<String>,
}

impl Journal {
    /// Same Hands' map was taken out of the registry, and what was there before it is back. `loaded`: the map
    /// that Windows loaded when it started. Is there anything to wait for until a restart?
    pub fn remove(&mut self, loaded: Option<&ScancodeMap>, now: u64) -> bool {
        let nothing = ScancodeMap::default();
        let back = decode_hex(&self.original).unwrap_or_default();
        let waits = !loaded.unwrap_or(&nothing).same_set(&back);
        self.removed_map = loaded.filter(|_| waits).map(|m| hex(&m.encode()));
        self.removed_at = waits.then_some(now);
        (self.applied, self.applied_at) = (None, None);
        waits
    }

    /// The map Same Hands wrote last, with what it found and kept.
    fn applied_map(&self) -> Option<ScancodeMap> {
        decode_hex(&self.applied)
    }

    /// The part of it that is Same Hands' own.
    fn own_entries(&self) -> Option<ScancodeMap> {
        let mut own = self.applied_map()?;
        if let Some(found) = decode_hex(&self.original) {
            own.entries.retain(|e| !found.entries.contains(e));
        }
        Some(own)
    }
}

fn decode_hex(h: &Option<String>) -> Option<ScancodeMap> {
    h.as_deref().and_then(unhex).and_then(|b| ScancodeMap::decode(&b).ok())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapState {
    NotInstalled,
    PendingReboot,
    Active,
    RemovalPending,
}

#[derive(Clone, Debug)]
pub struct MapStatus {
    pub registry: Option<ScancodeMap>,
    pub registry_raw: Option<Vec<u8>>,
    pub journal: Option<Journal>,
    pub state: MapState,
    /// The map Windows loaded at this boot (best knowledge).
    pub active: Option<ScancodeMap>,
    pub demoted_this_boot: bool,
}

impl MapStatus {
    /// The state in words. After a change only the change waits; the map from before goes on working.
    pub fn describe(&self) -> &'static str {
        match (self.state, &self.active) {
            (MapState::NotInstalled, _) => "not installed",
            (MapState::PendingReboot, None) => "written; Restart (not Shut down) to turn it on",
            (MapState::PendingReboot, Some(_)) => "active; the last change to it waits for a Restart",
            (MapState::Active, _) => "active",
            (MapState::RemovalPending, _) => "removed; it goes on working until a Restart",
        }
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect()
}

pub fn read_registry() -> Result<Option<Vec<u8>>, String> {
    registry::get_binary(Hive::LocalMachine, KEY_PATH, VALUE)
}

pub fn read_journal() -> Option<Journal> {
    let text = std::fs::read_to_string(crate::paths::journal_path()).ok()?;
    serde_json::from_str(&text).ok()
}

/// What to journal as `loaded`; "no map" is a map without entries.
pub fn loaded_hex(active: Option<&ScancodeMap>) -> Option<String> {
    Some(hex(&active.cloned().unwrap_or_default().encode()))
}

/// The `original` to journal for an apply. A re-apply (the journal records an applied value) keeps
/// the original captured when Same Hands first wrote. A new apply cycle (nothing applied: first use, or
/// after `remove` / `uninstall`) captures the registry value as it is now, never an older journal
/// value: the user may have changed or deleted a foreign map in between, and `remove` must restore
/// what was there right before this cycle. `desired` is the map Same Hands generates: its entries in
/// the registry are Same Hands' own even if the journal got lost, so they are never an original.
pub fn original_for_apply(
    journal: &Journal,
    registry_now: Option<&[u8]>,
    desired: &ScancodeMap,
) -> Option<String> {
    if applied_still_present(journal, registry_now) {
        return journal.original.clone();
    }
    let raw = registry_now?;
    let Ok(mut now) = ScancodeMap::decode(raw) else { return Some(hex(raw)) };
    let all = now.entries.len();
    now.entries.retain(|e| !desired.entries.contains(e));
    match now.entries.len() {
        n if n == all => Some(hex(raw)),
        0 => None,
        _ => Some(hex(&now.encode())),
    }
}

/// Whether the map Same Hands last applied is still in the registry: every entry the journal records
/// as applied is in the current value. False when nothing is recorded as applied, and also when the
/// value was changed back by a route that does not update the journal (the restore script, a
/// double-clicked backup .reg, another tool): the journal is then stale, so an apply starts a new
/// cycle (fresh original, fresh backup) and `remove` must not write the old original over whatever
/// is there now.
pub fn applied_still_present(journal: &Journal, registry_now: Option<&[u8]>) -> bool {
    let ours = journal.applied_map();
    let current = registry_now.and_then(|b| ScancodeMap::decode(b).ok());
    match (ours, current) {
        (Some(o), Some(c)) => !o.entries.is_empty() && o.entries.iter().all(|e| c.entries.contains(e)),
        _ => false,
    }
}

/// Write the journal and flush it to disk (journal-before-write).
pub fn write_journal(j: &Journal) -> Result<(), String> {
    write_journal_to(&crate::paths::journal_path(), j)
}

/// Write `j` to `p` atomically: a flushed temporary file next to it, then a rename over it, so a
/// crash mid-write leaves the old journal or the new one, never a truncated file (which would read
/// as "no journal" and make the next apply forget the original map). If the rename is refused (a
/// reader holds the file open), fall back to writing in place, flushed, as before.
fn write_journal_to(p: &std::path::Path, j: &Journal) -> Result<(), String> {
    use std::io::Write;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(j).map_err(|e| e.to_string())?;
    let write_flushed = |path: &std::path::Path| -> Result<(), String> {
        let mut f = std::fs::File::create(path).map_err(|e| format!("writing {}: {e}", path.display()))?;
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())
    };
    let tmp = p.with_extension("json.tmp");
    write_flushed(&tmp)?;
    if std::fs::rename(&tmp, p).is_err() {
        let _ = std::fs::remove_file(&tmp);
        write_flushed(p)?;
    }
    Ok(())
}

/// The key line of the backup `.reg` file (HKEY_LOCAL_MACHINE form of `KEY_PATH`).
const BACKUP_REG_KEY_LINE: &str = r"[HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Control\Keyboard Layout]";

/// Text (CRLF) of a Windows `.reg` file that restores the `Scancode Map` value to `original`:
/// `Some(bytes)` writes those bytes back, `None` deletes the value (there was none before). A user
/// can double-click this file and Restart to undo Same Hands' map without Same Hands' binaries.
///
/// Pure (no IO): `write_backup_reg` wraps it, and it is unit-tested byte-for-byte.
pub fn backup_reg_text(original: Option<&[u8]>) -> String {
    let value = match original {
        None => "-".to_string(),
        Some(bytes) => {
            let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
            format!("hex:{}", hex.join(","))
        }
    };
    format!(
        "Windows Registry Editor Version 5.00\r\n\r\n{BACKUP_REG_KEY_LINE}\r\n\"{VALUE}\"={value}\r\n\r\n"
    )
}

/// `backup_reg_text` encoded as a Windows `.reg` file on disk: UTF-16 LE with a BOM.
pub fn backup_reg_bytes(original: Option<&[u8]>) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    for u in backup_reg_text(original).encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

/// Write (and flush) the backup `.reg` to `%ProgramData%\samehands\machine\scancode-map-original.reg`.
pub fn write_backup_reg(original: Option<&[u8]>) -> Result<(), String> {
    let p = crate::paths::map_backup_path();
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }
    let mut f = std::fs::File::create(&p).map_err(|e| format!("writing {}: {e}", p.display()))?;
    use std::io::Write;
    f.write_all(&backup_reg_bytes(original)).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    Ok(())
}

/// Demotion record for the current boot (`state.json`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DemotionState {
    pub demoted_boot: Option<u64>,
    pub scan: Option<u16>,
}

fn demotion_path() -> std::path::PathBuf {
    crate::paths::state_dir().join("state.json")
}

pub fn record_demotion(scan: u16) {
    let st = DemotionState { demoted_boot: Some(crate::util::boot_time_unix()), scan: Some(scan) };
    if let Ok(text) = serde_json::to_string(&st) {
        let p = demotion_path();
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, text);
    }
}

fn demoted_this_boot() -> bool {
    let Ok(text) = std::fs::read_to_string(demotion_path()) else { return false };
    let Ok(st) = serde_json::from_str::<DemotionState>(&text) else { return false };
    let boot = crate::util::boot_time_unix();
    // Boot times computed at different moments can differ by a second or two.
    st.demoted_boot.is_some_and(|b| b.abs_diff(boot) <= 5)
}

pub fn status() -> MapStatus {
    let registry_raw = read_registry().ok().flatten();
    let registry = registry_raw.as_deref().and_then(|b| ScancodeMap::decode(b).ok());
    let journal = read_journal();
    let boot = crate::util::boot_time_unix();
    let demoted = demoted_this_boot();
    let (state, active) = judge(registry_raw.as_deref(), journal.as_ref(), boot);
    let (state, active) =
        if demoted && state == MapState::Active { (MapState::PendingReboot, None) } else { (state, active) };
    MapStatus { registry, registry_raw, journal, state, active, demoted_this_boot: demoted }
}

/// The state of the map in the registry, and the map Windows loaded at `boot`.
fn judge(
    registry_raw: Option<&[u8]>,
    journal: Option<&Journal>,
    boot: u64,
) -> (MapState, Option<ScancodeMap>) {
    let registry = registry_raw.and_then(|b| ScancodeMap::decode(b).ok());
    match (&registry, journal) {
        // Also with a map in the registry: the one from before Same Hands, which waits as well.
        (_, Some(j)) if j.applied.is_none() && j.removed_at.is_some_and(|t| t + 2 > boot) => {
            (MapState::RemovalPending, decode_hex(&j.removed_map))
        }
        (None, _) => (MapState::NotInstalled, None),
        (Some(reg), Some(j))
            if j.applied.as_deref().map(str::to_ascii_uppercase) == registry_raw.map(hex) =>
        {
            match j.applied_at {
                Some(t) if t + 2 > boot => {
                    let loaded = match &j.loaded {
                        None => decode_hex(&j.original),
                        some => decode_hex(some).filter(|m| !m.is_empty()),
                    };
                    let same = loaded.as_ref().is_some_and(|m| m.same_set(reg));
                    (if same { MapState::Active } else { MapState::PendingReboot }, loaded)
                }
                _ => (MapState::Active, Some(reg.clone())),
            }
        }
        // A map we did not write (or a journal that does not match): assume Windows loaded it.
        (Some(reg), _) => (MapState::Active, Some(reg.clone())),
    }
}

pub fn lock_disabled() -> bool {
    const P: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\System";
    registry::get_dword(Hive::CurrentUser, P, "DisableLockWorkstation").unwrap_or(0) != 0
        || registry::get_dword(Hive::LocalMachine, P, "DisableLockWorkstation").unwrap_or(0) != 0
}

/// Host facts for the compiler. `assume` forces the map state (`--assume-map active|none`).
pub fn host_facts(assume: Option<Assume>, desired: Option<&ScancodeMap>) -> HostFacts {
    let active_map = match assume {
        Some(Assume::Active) => desired.cloned(),
        Some(Assume::None) => None,
        None => status().active,
    };
    HostFacts { active_map, lock_disabled: lock_disabled(), ..HostFacts::default() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assume {
    Active,
    None,
}

/// What the registry needs so that it holds the wanted map.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Change {
    None,
    /// No map is wanted: Same Hands' own goes, and what was there before it comes back.
    Remove,
    Write(ScancodeMap),
}

/// `desired` = the map the settings need (without entries: none). Entries of someone else stay; Same
/// Hands' own from an earlier choice (of keyboard, shortcuts, sides or Windows key) go.
pub fn change(
    desired: &ScancodeMap,
    registry: Option<&ScancodeMap>,
    journal: Option<&Journal>,
) -> Result<Change, String> {
    let write = merge_foreign(desired, registry, journal.and_then(Journal::own_entries).as_ref())?;
    Ok(match registry {
        Some(now) if now.same_set(&write) => Change::None,
        None if write.is_empty() => Change::None,
        _ if desired.is_empty() => Change::Remove,
        _ => Change::Write(write),
    })
}

/// Whether the registry holds the wanted map (when none is wanted: nothing of Same Hands').
pub fn is_written(desired: &ScancodeMap, registry: Option<&ScancodeMap>, journal: Option<&Journal>) -> bool {
    change(desired, registry, journal) == Ok(Change::None)
}

/// Merge foreign entries of the current value into the desired map (generator rule 6).
fn merge_foreign(
    desired: &ScancodeMap,
    current: Option<&ScancodeMap>,
    ours: Option<&ScancodeMap>,
) -> Result<ScancodeMap, String> {
    let mut out = desired.clone();
    let Some(cur) = current else { return Ok(out) };
    for e in &cur.entries {
        // Entries we wrote before are ours, not foreign.
        if ours.is_some_and(|o| o.entries.contains(e)) {
            continue;
        }
        match desired.entries.iter().find(|d| d.from == e.from) {
            Some(d) if d.to == e.to => {}
            Some(_) => {
                return Err(format!(
                    "the existing Scancode Map maps {} differently; remove that entry first (or `samehands scancode-map remove`)",
                    ScancodeMap::describe_entry(e)
                ));
            }
            None => out.entries.push(*e),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_config::MapEntry;
    use samehands_core::Os;

    /// "Waiting for a Restart" alone reads as if nothing worked; after a change only the change waits.
    #[test]
    fn a_waiting_change_says_that_the_rest_goes_on_working() {
        let map = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        let status = |state, active| MapStatus {
            registry: Some(map.clone()),
            registry_raw: None,
            journal: None,
            state,
            active,
            demoted_this_boot: false,
        };
        let first = status(MapState::PendingReboot, None).describe();
        let changed = status(MapState::PendingReboot, Some(map.clone())).describe();
        assert_eq!(first, "written; Restart (not Shut down) to turn it on");
        assert_eq!(changed, "active; the last change to it waits for a Restart");
        assert_eq!(status(MapState::Active, Some(map.clone())).describe(), "active");
    }

    /// Every change of the Windows key, there and back: the app must ask for the admin step again.
    #[test]
    fn a_map_with_entries_of_an_earlier_windows_key_is_not_written() {
        let map = |windows_key: &str| {
            let text = format!("version = 1\n[keyboard.apple]\nwindows_key = \"{windows_key}\"\n");
            samehands_config::shortcuts::library(&text, Os::Windows).map
        };
        let caps_as_ctrl = MapEntry { from: 0x003A, to: 0x001D };
        let keys = ["MetaRight", "none", "CapsLock", "MetaLeft", "AltRight"];
        for (old, new) in keys.iter().flat_map(|o| keys.iter().map(move |n| (*o, *n))) {
            let (was, wanted) = (map(old), map(new));
            let journal = Journal { applied: Some(hex(&was.encode())), ..Journal::default() };
            let written = |r: &ScancodeMap| is_written(&wanted, Some(r), Some(&journal));
            assert_eq!(written(&was), was.same_set(&wanted), "{old} -> {new}");
        }
        // Someone else's entry stays and does not count against us.
        let mut both = map("MetaRight");
        both.entries.push(caps_as_ctrl);
        assert!(is_written(&map("MetaRight"), Some(&both), None));
        assert!(!is_written(&map("MetaRight"), None, None));
    }

    /// A Windows keyboard with Windows shortcuts needs no map: done once ours is out of the registry.
    #[test]
    fn no_map_is_what_the_registry_holds_when_nothing_of_ours_is_in_it() {
        let none = ScancodeMap::default();
        let ours = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        let theirs = ScancodeMap { entries: vec![MapEntry { from: 0x003A, to: 0x001D }] };
        let journal = Journal { applied: Some(hex(&ours.encode())), ..Journal::default() };
        assert_eq!(change(&none, None, None), Ok(Change::None));
        assert_eq!(change(&none, Some(&theirs), None), Ok(Change::None), "someone else's map stays");
        assert_eq!(change(&none, Some(&ours), Some(&journal)), Ok(Change::Remove));
        assert_eq!(change(&none, None, Some(&journal)), Ok(Change::None));
        assert_eq!(change(&ours, None, None), Ok(Change::Write(ours.clone())));
    }

    /// Caps Lock as Control, set with another tool, through every change of our own map.
    #[test]
    fn a_map_that_was_there_before_survives_every_change_of_ours() {
        let theirs = ScancodeMap { entries: vec![MapEntry { from: 0x003A, to: 0x001D }] };
        let map = |text: &str| samehands_config::shortcuts::library(text, Os::Windows).map;
        let mac = map("version = 1\n");
        let windows = map("version = 1\n[profile]\nshortcuts = \"windows\"\n");
        let (mut registry, mut journal) = (theirs.clone(), Journal::default());
        for wanted in [&mac, &windows, &mac] {
            let Ok(Change::Write(write)) = change(wanted, Some(&registry), Some(&journal)) else {
                panic!("nothing to write for {wanted:?}")
            };
            assert_eq!(write.entries.len(), wanted.entries.len() + 1);
            assert!(write.entries.contains(&theirs.entries[0]));
            journal = Journal {
                original: original_for_apply(&journal, Some(&registry.encode()), wanted),
                applied: Some(hex(&write.encode())),
                ..Journal::default()
            };
            assert_eq!(journal.original, Some(hex(&theirs.encode())));
            registry = write;
            assert_eq!(change(wanted, Some(&registry), Some(&journal)), Ok(Change::None), "once is enough");
        }
        assert_eq!(change(&ScancodeMap::default(), Some(&registry), Some(&journal)), Ok(Change::Remove));
        // Taken out: theirs is back, and nothing is left to do.
        let gone = Journal { applied: None, ..journal };
        assert_eq!(change(&ScancodeMap::default(), Some(&theirs), Some(&gone)), Ok(Change::None));
    }

    #[test]
    fn a_removed_map_works_until_the_restart_whatever_is_in_the_registry_now() {
        let ours = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        let theirs = ScancodeMap { entries: vec![MapEntry { from: 0x003A, to: 0x001D }] };
        let gone = Journal {
            original: Some(hex(&theirs.encode())),
            removed_at: Some(1500),
            removed_map: Some(hex(&ours.encode())),
            ..Journal::default()
        };
        let bytes = theirs.encode();
        for now in [None, Some(bytes.as_slice())] {
            assert_eq!(judge(now, Some(&gone), 1000), (MapState::RemovalPending, Some(ours.clone())));
        }
        assert_eq!(judge(None, Some(&gone), 2000), (MapState::NotInstalled, None));
        assert_eq!(judge(Some(&bytes), Some(&gone), 2000), (MapState::Active, Some(theirs)));
    }

    /// Turned on and off again, or an installation that failed: nothing waits for a restart.
    #[test]
    fn a_map_that_windows_never_loaded_leaves_nothing_to_wait_for() {
        let ours = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        let theirs = ScancodeMap { entries: vec![MapEntry { from: 0x003A, to: 0x001D }] };
        let bytes = theirs.encode();
        for (before, state) in [(None, MapState::NotInstalled), (Some(&theirs), MapState::Active)] {
            let mut j = Journal {
                original: before.map(|m| hex(&m.encode())),
                applied: Some(hex(&ours.encode())),
                applied_at: Some(1500),
                ..Journal::default()
            };
            assert!(!j.remove(before, 1600));
            let now = before.map(|_| bytes.as_slice());
            assert_eq!(judge(now, Some(&j), 1000), (state, before.cloned()));
            // Windows had loaded it.
            j.applied = Some(hex(&ours.encode()));
            assert!(j.remove(Some(&ours), 1600));
            assert_eq!(judge(now, Some(&j), 1000), (MapState::RemovalPending, Some(ours.clone())));
        }
    }

    /// The engine must go on with the map Windows still uses, or every shortcut stops until the Restart.
    #[test]
    fn a_changed_map_leaves_the_loaded_one_active_until_the_restart() {
        let map = |text: &str| samehands_config::shortcuts::library(text, Os::Windows).map;
        let both = map("version = 1\n");
        let left = map("version = 1\n[keyboard.apple.roles.mac]\nControlRight = \"none\"\n");
        assert!(!both.same_set(&left));
        let (boot, bytes) = (1000, |m: &ScancodeMap| m.encode());
        let journal = |applied: &ScancodeMap, loaded: Option<&ScancodeMap>, at: u64| Journal {
            applied: Some(hex(&bytes(applied))),
            applied_at: Some(at),
            loaded: loaded_hex(loaded),
            ..Journal::default()
        };
        // First installation: nothing is loaded yet.
        let first = journal(&both, None, 1500);
        assert_eq!(judge(Some(&bytes(&both)), Some(&first), boot), (MapState::PendingReboot, None));
        // After the Restart another map is written.
        assert_eq!(judge(Some(&bytes(&both)), Some(&first), 2000), (MapState::Active, Some(both.clone())));
        let changed = journal(&left, Some(&both), 2500);
        assert_eq!(
            judge(Some(&bytes(&left)), Some(&changed), 2000),
            (MapState::PendingReboot, Some(both.clone()))
        );
        assert_eq!(judge(Some(&bytes(&left)), Some(&changed), 3000), (MapState::Active, Some(left.clone())));
        // Changed back before the Restart: nothing is left to wait for.
        let back = journal(&both, Some(&both), 2600);
        assert_eq!(judge(Some(&bytes(&both)), Some(&back), 2000), (MapState::Active, Some(both.clone())));
        // A journal of an earlier version knows only what was there before Same Hands.
        let old = Journal { loaded: None, original: Some(hex(&bytes(&left))), ..first };
        assert_eq!(judge(Some(&bytes(&both)), Some(&old), boot), (MapState::PendingReboot, Some(left)));
    }

    #[test]
    fn a_lost_journal_never_makes_our_own_map_the_original() {
        let ours = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        let caps = MapEntry { from: 0x003A, to: 0x001D };
        let mut both = ours.clone();
        both.entries.push(caps);
        let lost = Journal::default();
        assert_eq!(original_for_apply(&lost, Some(&ours.encode()), &ours), None);
        let foreign = ScancodeMap { entries: vec![caps] };
        assert_eq!(original_for_apply(&lost, Some(&both.encode()), &ours), Some(hex(&foreign.encode())));
    }

    #[test]
    fn a_new_apply_cycle_captures_the_registry_as_it_is_now() {
        let ours = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        let foreign = [0u8, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0x1D, 0, 0x3A, 0, 0, 0, 0, 0];
        // First apply over a foreign map: the foreign bytes are the original.
        let fresh = Journal::default();
        assert_eq!(original_for_apply(&fresh, Some(&foreign), &ours), Some(hex(&foreign)));
        // Re-apply while Same Hands' merged map is still in the registry: the first original is kept.
        let merged = ScancodeMap {
            entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }, MapEntry { from: 0x003A, to: 0x001D }],
        }
        .encode();
        let applied = Journal {
            original: Some(hex(&foreign)),
            applied: Some(hex(&merged)),
            applied_at: Some(1),
            ..Journal::default()
        };
        assert_eq!(original_for_apply(&applied, Some(&merged), &ours), Some(hex(&foreign)));
        // After remove/uninstall the user deleted the foreign map by other means: the next apply
        // must journal "no map", not the stale foreign bytes (or remove would bring them back).
        let removed = Journal {
            original: Some(hex(&foreign)),
            applied: None,
            applied_at: None,
            removed_at: Some(2),
            ..Journal::default()
        };
        assert_eq!(original_for_apply(&removed, None, &ours), None);
        assert_eq!(original_for_apply(&removed, Some(&foreign), &ours), Some(hex(&foreign)));
    }

    #[test]
    fn the_journal_is_replaced_whole() {
        let dir = std::env::temp_dir().join(format!("samehands-journal-test-{}", std::process::id()));
        let p = dir.join("machine").join("journal.json");
        let first = Journal { original: Some("AA".into()), applied: Some("BB".into()), ..Journal::default() };
        write_journal_to(&p, &first).expect("first write");
        let second = Journal { original: Some("AA".into()), removed_at: Some(7), ..Journal::default() };
        write_journal_to(&p, &second).expect("replace");
        let back: Journal = serde_json::from_str(&std::fs::read_to_string(&p).expect("read")).expect("parse");
        assert_eq!(back, second);
        assert!(!p.with_extension("json.tmp").exists(), "no temporary file left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_way_back_outside_samehands_also_starts_a_new_cycle() {
        // Third review, k0/k3: the restore script (or a double-clicked backup .reg, or another tool)
        // puts the original back without touching the journal, which still records `applied`.
        let desired = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        let ours = desired.encode();
        let foreign = ScancodeMap { entries: vec![MapEntry { from: 0x003A, to: 0x001D }] }.encode();
        let both = ScancodeMap {
            entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }, MapEntry { from: 0x003A, to: 0x001D }],
        }
        .encode();
        let stale =
            Journal { original: None, applied: Some(hex(&ours)), applied_at: Some(1), ..Journal::default() };
        // Same Hands' map is still there: a re-apply keeps the original it journaled first.
        assert!(applied_still_present(&stale, Some(&ours)));
        assert_eq!(original_for_apply(&stale, Some(&ours), &desired), None);
        // The user added an entry next to Same Hands': still Same Hands' cycle.
        assert!(applied_still_present(&stale, Some(&both)));
        // Restored to "no map", then the user set a map of their own: that map is the new original.
        assert!(!applied_still_present(&stale, Some(&foreign)));
        assert_eq!(original_for_apply(&stale, Some(&foreign), &desired), Some(hex(&foreign)));
        // Restored to "no map": nothing of Same Hands' is left.
        assert!(!applied_still_present(&stale, None));
        assert_eq!(original_for_apply(&stale, None, &desired), None);
        // Nothing recorded as applied, or an unreadable record: never "still present".
        assert!(!applied_still_present(&Journal::default(), Some(&ours)));
        let garbled = Journal { applied: Some("zz".into()), ..Journal::default() };
        assert!(!applied_still_present(&garbled, Some(&ours)));
    }

    #[test]
    fn hex_round_trip() {
        let b = vec![0, 1, 0xAB, 0xFF];
        assert_eq!(unhex(&hex(&b)).unwrap(), b);
    }

    #[test]
    fn foreign_merge() {
        let desired = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        let cur = ScancodeMap { entries: vec![MapEntry { from: 0x003A, to: 0x0001 }] };
        let m = merge_foreign(&desired, Some(&cur), None).unwrap();
        assert_eq!(m.entries.len(), 2);
        let conflict = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0x003A }] };
        assert!(merge_foreign(&desired, Some(&conflict), None).is_err());
    }

    const HEADER: &str = "Windows Registry Editor Version 5.00\r\n\r\n\
[HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Keyboard Layout]\r\n";

    #[test]
    fn backup_reg_none_is_a_delete() {
        // No prior value -> importing the file deletes the value ("=-").
        assert_eq!(backup_reg_text(None), format!("{HEADER}\"Scancode Map\"=-\r\n\r\n"));
    }

    #[test]
    fn backup_reg_some_is_lowercase_comma_hex() {
        let orig = [0x00u8, 0x11, 0xAB, 0xFF];
        assert_eq!(backup_reg_text(Some(&orig)), format!("{HEADER}\"Scancode Map\"=hex:00,11,ab,ff\r\n\r\n"));
    }

    #[test]
    fn backup_reg_bytes_are_utf16le_with_bom_and_crlf() {
        let bytes = backup_reg_bytes(None);
        // BOM.
        assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
        // First code unit 'W' (0x57) little-endian.
        assert_eq!(&bytes[2..4], &[0x57, 0x00]);
        // Exactly BOM + two bytes per UTF-16 code unit of the text.
        let text = backup_reg_text(None);
        assert_eq!(bytes.len(), 2 + text.encode_utf16().count() * 2);
        // Every LF is part of a CRLF (no lone LF), and the header line comes first.
        assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
        assert!(text.starts_with("Windows Registry Editor Version 5.00\r\n"));
    }

    #[test]
    fn backup_reg_matches_the_real_map_bytes() {
        // The bytes Same Hands writes for the default map decode back through the same hex.
        let map = ScancodeMap { entries: vec![MapEntry { from: 0xE05B, to: 0xE01D }] };
        let encoded = map.encode();
        let text = backup_reg_text(Some(&encoded));
        let hex: String = encoded.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(",");
        assert!(text.contains(&format!("\"Scancode Map\"=hex:{hex}\r\n")));
    }
}
