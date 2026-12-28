//! The programs of a desktop talk to each other over D-Bus. These are the names of ours.

use std::time::Duration;
use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;

/// The engine: `samehandsd`.
pub const ENGINE: &str = "io.github.samehands.Engine";
pub const ENGINE_PATH: &str = "/io/github/samehands/Engine";
/// The desktop, and what our extension in it answers there.
pub const GNOME: &str = "org.gnome.Shell";
pub const SHELL: &str = "io.github.samehands.Shell";
pub const SHELL_PATH: &str = "/io/github/samehands/Shell";

/// Whoever is asked may hang.
const PATIENCE: Duration = Duration::from_secs(3);

/// The bus of the user's desktop.
pub fn session() -> zbus::Result<Connection> {
    Builder::session()?.method_timeout(PATIENCE).build()
}

/// The bus of the computer. It is always here, whatever `DBUS_SYSTEM_BUS_ADDRESS` says: whoever starts a
/// program that brings rights along could name a bus of their own there, and play the login service on it.
pub fn system() -> zbus::Result<Connection> {
    Builder::address("unix:path=/run/dbus/system_bus_socket")?.method_timeout(PATIENCE).build()
}

/// The bus of the desktop is always here. A program that brings rights along must not be sent to another
/// one, where somebody else plays the desktop.
pub fn standard_address() -> String {
    format!("unix:path=/run/user/{}/bus", rustix::process::getuid().as_raw())
}
