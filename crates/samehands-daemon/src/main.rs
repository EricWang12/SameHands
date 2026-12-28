//! samehandsd.exe: supervisor (default) + worker. GUI subsystem: no console window when started
//! by the logon task. `--foreground` runs the worker alone with logs on stderr (dev mode; start it
//! from an elevated terminal to reach elevated windows). The logic lives in the crate's library so
//! the test-only `samehandsd-e2e` binary can share it without sharing this source file.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

fn main() {
    std::process::exit(samehands_daemon::run());
}
