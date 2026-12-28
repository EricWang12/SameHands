//! Start, stop and locate the real daemon (`samehandsd-e2e.exe`) and its worker through the CLI
//! (`samehands.exe`). Only process control — the keyboard behaviour comes from the real binaries.

use std::path::Path;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

pub const DAEMON_EXE: &str = "samehandsd-e2e.exe";
pub const CLI_EXE: &str = "samehands.exe";

/// Both binaries the driver needs are present in `bin`.
pub fn binaries_present(bin: &Path) -> bool {
    bin.join(DAEMON_EXE).exists() && bin.join(CLI_EXE).exists()
}

/// Ask any running Same Hands to stop (so the e2e daemon is the only one with a hook).
pub fn stop_existing(bin: &Path) {
    let _ = Command::new(bin.join(CLI_EXE)).arg("stop").status();
}

/// Start `samehandsd-e2e.exe --e2e-input` (supervisor mode). The returned child is the supervisor;
/// it spawns the worker.
pub fn start(bin: &Path) -> std::io::Result<Child> {
    Command::new(bin.join(DAEMON_EXE)).arg("--e2e-input").spawn()
}

/// Pid of the current worker (a `samehandsd-e2e.exe` child of the supervisor), if one is running.
pub fn worker_pid(supervisor_pid: u32) -> Option<u32> {
    super::winutil::children_named(supervisor_pid, DAEMON_EXE).into_iter().min()
}

/// Wait up to `timeout_ms` for a worker to appear; returns its pid.
pub fn wait_for_worker(supervisor_pid: u32, timeout_ms: u64) -> Option<u32> {
    let until = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if let Some(pid) = worker_pid(supervisor_pid) {
            return Some(pid);
        }
        if Instant::now() >= until {
            return None;
        }
        super::winutil::pump_messages(100);
    }
}

/// Wait up to `timeout_ms` for a worker other than `old_pid` to be running; returns its pid.
pub fn wait_for_new_worker(supervisor_pid: u32, old_pid: u32, timeout_ms: u64) -> Option<u32> {
    let until = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if let Some(pid) = worker_pid(supervisor_pid)
            && pid != old_pid
        {
            return Some(pid);
        }
        if Instant::now() >= until {
            return None;
        }
        super::winutil::pump_messages(100);
    }
}
