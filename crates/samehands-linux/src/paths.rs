//! Where the user's files are.

use samehands_host::configio::ConfigRoot;
use std::path::PathBuf;

fn folder(variable: &str, in_home: &str) -> PathBuf {
    let given = std::env::var_os(variable).map(PathBuf::from).filter(|p| p.is_absolute());
    let base = given.unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(in_home));
    base.join("samehands")
}

/// The settings: `~/.config/samehands`.
pub fn config_root(explicit: Option<PathBuf>) -> ConfigRoot {
    ConfigRoot::choose(explicit, &state_dir().join("machine.toml"), folder("XDG_CONFIG_HOME", ".config"))
}

/// What is true for this computer alone, and copies of settings that worked.
pub fn state_dir() -> PathBuf {
    folder("XDG_STATE_HOME", ".local/state")
}
