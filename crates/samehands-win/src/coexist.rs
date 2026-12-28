//! Coexistence checks (design §4.17): PowerToys Keyboard Manager, input-language hotkeys,
//! VirtualBox's Host key. Read-only.

use crate::registry::{self, Hive};
use crate::util::{OwnedHandle, from_wide};
use samehands_config::{AdvisoryFacts, ScancodeMap};
use samehands_core::Key;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

pub struct Process {
    /// Lower case.
    pub name: String,
    pub pid: u32,
    pub parent: u32,
}

/// The running processes.
pub fn processes() -> Vec<Process> {
    let mut out = Vec::new();
    // SAFETY: snapshot of all processes; the handle is closed by OwnedHandle.
    let snap = OwnedHandle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) });
    if !snap.is_valid() {
        return out;
    }
    // SAFETY: PROCESSENTRY32W is plain data; dwSize must be set before the first call.
    let mut pe: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: valid snapshot handle and entry buffer.
    let mut ok = unsafe { Process32FirstW(snap.0, &mut pe) };
    while ok != 0 {
        out.push(Process {
            name: from_wide(&pe.szExeFile).to_ascii_lowercase(),
            pid: pe.th32ProcessID,
            parent: pe.th32ParentProcessID,
        });
        // SAFETY: as above.
        ok = unsafe { Process32NextW(snap.0, &mut pe) };
    }
    out
}

pub fn process_running(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    processes().iter().any(|p| p.name == n)
}

fn powertoys_file(name: &str) -> Option<String> {
    let dir = crate::paths::local_appdata().join("Microsoft").join("PowerToys");
    std::fs::read_to_string(dir.join(name)).ok()
}

fn json(text: &str) -> Option<serde_json::Value> {
    serde_json::from_str(text).ok()
}

/// PowerToys Keyboard Manager is enabled in its settings and its engine is running.
pub fn powertoys_kbm_active() -> bool {
    let enabled = powertoys_file("settings.json")
        .and_then(|t| json(&t)?.get("enabled")?.get("Keyboard Manager")?.as_bool())
        .unwrap_or(false);
    enabled && process_running("PowerToys.KeyboardManagerEngine.exe")
}

/// It is, and it makes something else of a key that `map` moves: the user gets both changes, one after
/// the other. Many people with a Mac keyboard have the same swap there, and two swaps are none.
pub fn powertoys_kbm_changes(map: &ScancodeMap) -> bool {
    powertoys_kbm_active() && powertoys_kbm_rows().is_some_and(|rows| changes_a_key_of(&rows, map))
}

/// Keyboard Manager's file with the changes in use.
fn powertoys_kbm_rows() -> Option<String> {
    let settings = json(&powertoys_file(r"Keyboard Manager\settings.json")?)?;
    let name = settings.pointer("/properties/activeConfiguration/value")?.as_str()?;
    powertoys_file(&format!(r"Keyboard Manager\{name}.json"))
}

/// `file` = such a file, with the virtual-key codes of the keys it changes.
fn changes_a_key_of(file: &str, map: &ScancodeMap) -> bool {
    let moved: Vec<String> =
        map.entries.iter().filter_map(|e| Key::from_map_scan(e.to)).map(|k| k.vk().to_string()).collect();
    let file = json(file).unwrap_or_default();
    let rows = file.pointer("/remapKeys/inProcess").and_then(|r| r.as_array());
    let mut keys = rows.into_iter().flatten().filter_map(|r| r.get("originalKeys")?.as_str());
    keys.any(|k| moved.iter().any(|m| m == k))
}

/// Windows' Left Alt+Shift / Ctrl+Shift input-language hotkeys are on (`HKCU\Keyboard Layout\Toggle`
/// absent = defaults on; "3" = none).
pub fn input_hotkeys_enabled() -> bool {
    const P: &str = r"Keyboard Layout\Toggle";
    let v = |name: &str| registry::get_string(Hive::CurrentUser, P, name);
    let lang = v("Language Hotkey").or_else(|| v("Hotkey"));
    let layout = v("Layout Hotkey");
    lang.as_deref() != Some("3") || layout.as_deref() != Some("3")
}

/// VirtualBox's Host key is Right Ctrl (163) or unset, if VirtualBox is installed.
pub fn virtualbox_host_key_rctrl() -> Option<bool> {
    let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from)?;
    let xml = std::fs::read_to_string(home.join(".VirtualBox").join("VirtualBox.xml")).ok()?;
    match xml.find("GUI/Input/HostKeyCombination") {
        None => Some(true),
        Some(i) => {
            let rest = &xml[i..];
            let v = rest.split("value=\"").nth(1)?.split('"').next()?;
            Some(v.trim() == "163")
        }
    }
}

pub fn advisory() -> AdvisoryFacts {
    AdvisoryFacts {
        input_hotkeys_enabled: input_hotkeys_enabled(),
        kbm_enabled_with_rows: powertoys_kbm_active(),
        virtualbox_host_key_rctrl: virtualbox_host_key_rctrl(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_core::Os;

    #[test]
    fn keyboard_manager_is_in_the_way_where_it_changes_a_key_that_the_map_moves() {
        let map = |text: &str| samehands_config::shortcuts::library(text, Os::Windows).map;
        let places = map("version = 1\n[profile]\nshortcuts = \"windows\"\n");
        let file = |keys: &str| {
            let row = |k: &str| format!(r#"{{"originalKeys":"{k}","newRemapKeys":"162"}}"#);
            let rows: Vec<String> = keys.split_whitespace().map(row).collect();
            format!(
                r#"{{"remapKeys":{{"inProcess":[{}]}},"remapShortcuts":{{"global":[{}],"appSpecific":[]}}}}"#,
                rows.join(","),
                row("91;67")
            )
        };
        // F18 and Caps Lock are someone's own affair, and so is Win+C.
        assert!(!changes_a_key_of(&file("129 20"), &places));
        for key in ["91", "92", "164", "165"] {
            assert!(changes_a_key_of(&file(&format!("129 {key}")), &places), "{key}");
            assert!(!changes_a_key_of(&file(key), &ScancodeMap::default()), "{key}");
        }
        for broken in ["", "{", "{}", r#"{"remapKeys":{"inProcess":[{}]}}"#] {
            assert!(!changes_a_key_of(broken, &places), "{broken}");
        }
    }
}
