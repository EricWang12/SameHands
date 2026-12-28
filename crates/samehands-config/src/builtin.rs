//! Built-in data, embedded in every binary (D9). `samehands data dump <dir>` writes these out.

use crate::model::{FileKind, SourceFile};
use samehands_core::Os;

/// (logical path, contents), in load order.
pub const FILES: &[(&str, &str)] = &[
    ("data/defaults.toml", include_str!("../../../data/defaults.toml")),
    ("data/keyboards/apple.toml", include_str!("../../../data/keyboards/apple.toml")),
    ("data/keyboards/pc.toml", include_str!("../../../data/keyboards/pc.toml")),
    ("data/hosts/windows.toml", include_str!("../../../data/hosts/windows.toml")),
    ("data/hosts/macos.toml", include_str!("../../../data/hosts/macos.toml")),
    ("data/hosts/linux.toml", include_str!("../../../data/hosts/linux.toml")),
    ("data/catalog/apps/core.toml", include_str!("../../../data/catalog/apps/core.toml")),
    ("data/catalog/sessions.toml", include_str!("../../../data/catalog/sessions.toml")),
    ("data/catalog/actions/core.toml", include_str!("../../../data/catalog/actions/core.toml")),
    ("data/catalog/actions/text.toml", include_str!("../../../data/catalog/actions/text.toml")),
    ("data/catalog/actions/window.toml", include_str!("../../../data/catalog/actions/window.toml")),
    ("data/catalog/actions/system.toml", include_str!("../../../data/catalog/actions/system.toml")),
    ("data/catalog/actions/screenshot.toml", include_str!("../../../data/catalog/actions/screenshot.toml")),
    ("data/catalog/actions/browser.toml", include_str!("../../../data/catalog/actions/browser.toml")),
    ("data/catalog/actions/vscode.toml", include_str!("../../../data/catalog/actions/vscode.toml")),
    ("data/catalog/actions/terminal.toml", include_str!("../../../data/catalog/actions/terminal.toml")),
    ("data/profiles/mac.toml", include_str!("../../../data/profiles/mac.toml")),
    ("data/profiles/win.toml", include_str!("../../../data/profiles/win.toml")),
];

/// The starter `samehands.toml` of Windows (config-spec §13.1).
pub const STARTER: &str = include_str!("../../samehands-cli/src/starter.toml");

/// The `samehands.toml` that a new installation on `os` begins with.
pub const fn starter(os: Os) -> &'static str {
    match os {
        Os::Windows => STARTER,
        Os::Linux => include_str!("../../samehands-cli/src/starter-linux.toml"),
        Os::Macos => include_str!("../../samehands-cli/src/starter-macos.toml"),
    }
}

pub fn sources() -> Vec<SourceFile> {
    FILES.iter().map(|(name, text)| SourceFile::new(*name, FileKind::Builtin, *text)).collect()
}
