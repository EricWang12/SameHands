//! File locations (design §5.4, config-spec §2.2). The user's own folders come from %APPDATA% and
//! %LOCALAPPDATA%. The folders that only administrators can change never come from a variable: any
//! program of the user can set `ProgramFiles` or `ProgramData` for the processes that run as administrator.

use crate::registry::{Hive, get_unexpanded};
use std::path::{Path, PathBuf};

fn env_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(fallback))
}

pub fn appdata() -> PathBuf {
    env_dir("APPDATA", r"C:\Users\Default\AppData\Roaming")
}

pub fn local_appdata() -> PathBuf {
    env_dir("LOCALAPPDATA", r"C:\Users\Default\AppData\Local")
}

/// `C:\ProgramData`. Not from `SHGetKnownFolderPath`, which puts the variable `SystemDrive` into it.
pub fn program_data() -> PathBuf {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList";
    on_the_system_drive(get_unexpanded(Hive::LocalMachine, key, "ProgramData"), "ProgramData", &system32())
}

/// `C:\Program Files`.
pub fn program_files() -> PathBuf {
    let key = r"SOFTWARE\Microsoft\Windows\CurrentVersion";
    on_the_system_drive(
        get_unexpanded(Hive::LocalMachine, key, "ProgramFilesDir"),
        "Program Files",
        &system32(),
    )
}

/// A folder as the registry names it, with the drive that Windows runs from. Anything that is then not a
/// full path (another variable in it, say) becomes the usual folder.
fn on_the_system_drive(named: Option<String>, usual: &str, system32: &Path) -> PathBuf {
    let drive = system32.to_string_lossy().chars().take(2).collect::<String>();
    let full = named.map(|n| match n.get(..13) {
        Some(v) if v.eq_ignore_ascii_case("%SystemDrive%") => format!("{drive}{}", &n[13..]),
        _ => n,
    });
    match full {
        Some(p) if !p.contains('%') && p.get(1..3) == Some(":\\") => PathBuf::from(p),
        _ => PathBuf::from(format!("{drive}\\{usual}")),
    }
}

/// `%LOCALAPPDATA%\samehands\machine.toml` (local state, never synced).
pub fn local_machine_toml() -> PathBuf {
    local_appdata().join("samehands").join("machine.toml")
}

/// `%ProgramData%\samehands\` (see `shared_folder`: only administrators may change it).
pub fn shared_dir() -> PathBuf {
    program_data().join("samehands")
}

/// `%ProgramData%\samehands\machine\` (machine-wide state written by the elevated CLI).
pub fn machine_dir() -> PathBuf {
    shared_dir().join("machine")
}

/// `%ProgramData%\samehands\machine\journal.json` (Scancode Map original/applied bytes).
pub fn journal_path() -> PathBuf {
    machine_dir().join("journal.json")
}

/// File name of the Scancode Map backup that `scancode-map apply` writes next to the journal.
pub const MAP_BACKUP_FILE: &str = "scancode-map-original.reg";

/// `%ProgramData%\samehands\machine\scancode-map-original.reg`: the Scancode Map from before
/// Same Hands wrote it, as a `.reg` file (double-click it, then Restart, to undo without Same Hands).
pub fn map_backup_path() -> PathBuf {
    machine_dir().join(MAP_BACKUP_FILE)
}

/// The restore script and its double-click wrapper that `install` writes next to the binaries.
pub const RESTORE_PS1: &str = "restore-keyboard.ps1";
pub const RESTORE_CMD: &str = "restore-keyboard.cmd";

/// `C:\Program Files\samehands\restore-keyboard.cmd` (what the user double-clicks).
pub fn restore_cmd_path() -> PathBuf {
    install_dir().join(RESTORE_CMD)
}

/// `C:\Program Files\samehands\restore-keyboard.ps1` (the script the wrapper runs).
pub fn restore_ps1_path() -> PathBuf {
    install_dir().join(RESTORE_PS1)
}

/// Per-user state written by the elevated worker (logs, last-good, state.json).
pub fn state_dir() -> PathBuf {
    shared_dir().join(crate::util::user_name())
}

pub fn log_dir() -> PathBuf {
    if crate::util::is_elevated() {
        state_dir().join("logs")
    } else {
        local_appdata().join("samehands").join("logs")
    }
}

/// `C:\Windows\System32`, from Windows itself: an admin command must not take it from a variable.
pub fn system32() -> PathBuf {
    let mut buf = [0u16; 260];
    // SAFETY: the buffer and its length in characters.
    let n = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32)
    };
    match n as usize {
        n if n > 0 && n < buf.len() => PathBuf::from(crate::util::from_wide(&buf[..n])),
        _ => PathBuf::from(r"C:\Windows\System32"),
    }
}

pub fn install_dir() -> PathBuf {
    program_files().join("samehands")
}

/// The settings app.
pub const SETTINGS_EXE: &str = "samehands-settings.exe";

/// Its entry in everyone's Start menu.
pub fn start_menu_link() -> PathBuf {
    program_data().join(r"Microsoft\Windows\Start Menu\Programs\Same Hands.lnk")
}

pub use samehands_host::configio::ConfigRoot;

/// Config root lookup (first match wins): `--config <dir>` > `SAMEHANDS_CONFIG_DIR` >
/// `config_root` in local `machine.toml` > `%APPDATA%\samehands\`.
pub fn config_root(explicit: Option<PathBuf>) -> ConfigRoot {
    ConfigRoot::choose(explicit, &local_machine_toml(), appdata().join("samehands"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_protected_folders_do_not_follow_the_variables() {
        // Another process, because the variables of this one belong to all the tests.
        if std::env::var_os("SAMEHANDS_TEST_FOLDERS").is_some() {
            println!("{}|{}|{}", program_files().display(), program_data().display(), system32().display());
            return;
        }
        let me = std::env::current_exe().unwrap();
        let mut c = std::process::Command::new(me);
        c.args(["--exact", "paths::tests::the_protected_folders_do_not_follow_the_variables", "--nocapture"]);
        for v in ["ProgramFiles", "ProgramW6432", "ProgramData", "ALLUSERSPROFILE", "SystemDrive"] {
            c.env(v, r"X:\planted");
        }
        let out = c.env("SAMEHANDS_TEST_FOLDERS", "1").output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let expected = format!("{}|{}|", program_files().display(), program_data().display());
        assert!(text.contains(&expected) && !text.contains("planted") && !text.contains("X:"), "{text}");
        assert!(program_files().is_dir() && program_data().is_dir());
    }

    #[test]
    fn a_folder_from_the_registry_is_a_full_path() {
        let at = |named: &str| on_the_system_drive(Some(named.into()), "ProgramData", Path::new(r"D:\W\S"));
        assert_eq!(at(r"%SystemDrive%\ProgramData"), Path::new(r"D:\ProgramData"));
        assert_eq!(at(r"E:\Shared"), Path::new(r"E:\Shared"));
        for other in [r"%Planted%\x", r"\\server\share", "", "é"] {
            assert_eq!(at(other), Path::new(r"D:\ProgramData"), "{other}");
        }
        assert_eq!(
            on_the_system_drive(None, "ProgramData", Path::new(r"D:\W")),
            Path::new(r"D:\ProgramData")
        );
    }
}
