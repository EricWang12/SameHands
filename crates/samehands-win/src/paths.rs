//! File locations (design §5.4, config-spec §2.2). Paths come from %APPDATA%, %LOCALAPPDATA%,
//! %ProgramData% and %ProgramFiles%.

use std::path::PathBuf;

fn env_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(fallback))
}

pub fn appdata() -> PathBuf {
    env_dir("APPDATA", r"C:\Users\Default\AppData\Roaming")
}

pub fn local_appdata() -> PathBuf {
    env_dir("LOCALAPPDATA", r"C:\Users\Default\AppData\Local")
}

pub fn program_data() -> PathBuf {
    env_dir("ProgramData", r"C:\ProgramData")
}

pub fn program_files() -> PathBuf {
    env_dir("ProgramFiles", r"C:\Program Files")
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
