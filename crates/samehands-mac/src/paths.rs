//! Where the user's files are.

use samehands_host::configio::ConfigRoot;
use std::path::PathBuf;

fn library() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join("Library")
}

/// The settings: `~/Library/Application Support/samehands`.
pub fn config_root(explicit: Option<PathBuf>) -> ConfigRoot {
    let folder = library().join("Application Support").join("samehands");
    ConfigRoot::choose(explicit, &state_dir().join("machine.toml"), folder)
}

/// What is true for this computer alone, and copies of settings that worked.
pub fn state_dir() -> PathBuf {
    library().join("Application Support").join("samehands").join("local")
}

/// The file by which the Mac starts the engine when the user logs in.
pub fn agent() -> PathBuf {
    library().join("LaunchAgents").join(format!("{}.plist", crate::setup::AGENT))
}

pub fn log() -> PathBuf {
    library().join("Logs").join("samehands.log")
}
