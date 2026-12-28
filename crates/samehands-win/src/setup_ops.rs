//! Per-user setup changes (design §7.4 step 5), journaled for `samehands setup --undo`:
//! turning off Windows' Left Alt+Shift / Ctrl+Shift input-language hotkeys.

use crate::registry::{self, Hive};
use serde::{Deserialize, Serialize};
use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_SETLANGTOGGLE, SystemParametersInfoW};

const TOGGLE: &str = r"Keyboard Layout\Toggle";
const NAMES: [&str; 3] = ["Hotkey", "Language Hotkey", "Layout Hotkey"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SetupJournal {
    /// Original values (None = the value did not exist).
    pub toggle: Option<Vec<(String, Option<String>)>>,
}

fn journal_path() -> std::path::PathBuf {
    crate::paths::local_appdata().join("samehands").join("setup-journal.json")
}

pub fn read_journal() -> SetupJournal {
    std::fs::read_to_string(journal_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn write_journal(j: &SetupJournal) -> Result<(), String> {
    let p = journal_path();
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(p, serde_json::to_string_pretty(j).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn apply_toggle_change() {
    // SAFETY: asks Windows to re-read the hotkey settings; no buffers.
    unsafe { SystemParametersInfoW(SPI_SETLANGTOGGLE, 0, std::ptr::null_mut(), 0) };
}

pub fn disable_input_hotkeys() -> Result<(), String> {
    let mut j = read_journal();
    if j.toggle.is_none() {
        j.toggle = Some(
            NAMES
                .iter()
                .map(|n| (n.to_string(), registry::get_string(Hive::CurrentUser, TOGGLE, n)))
                .collect(),
        );
        write_journal(&j)?;
    }
    for n in NAMES {
        registry::set_string(Hive::CurrentUser, TOGGLE, n, "3")?;
    }
    apply_toggle_change();
    Ok(())
}

/// Restore what `disable_input_hotkeys` changed. Returns false if there was nothing to undo.
pub fn undo_input_hotkeys() -> Result<bool, String> {
    let mut j = read_journal();
    let Some(orig) = j.toggle.take() else { return Ok(false) };
    for (name, value) in orig {
        match value {
            Some(v) => registry::set_string(Hive::CurrentUser, TOGGLE, &name, &v)?,
            None => registry::delete_value(Hive::CurrentUser, TOGGLE, &name)?,
        }
    }
    apply_toggle_change();
    write_journal(&j)?;
    Ok(true)
}
