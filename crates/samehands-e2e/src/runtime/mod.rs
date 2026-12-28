//! The Windows-only runtime: it installs the recorder, starts the real daemon, drives the suites
//! and writes the report. None of this is reachable from `cargo test` (the suites live here, behind
//! the sandbox interlock); only the pure modules are unit-tested.

mod daemon;
mod inject;
pub mod recorder;
mod suites;
mod winutil;

use crate::report::{Check, Report};
use crate::scenario;
use recorder::Recorder;
use std::path::Path;

/// Run the requested suites against the real binaries in `bin`, write `e2e-report.{json,md}` into
/// `out`, and return the process exit code (0 all passed, 1 any failure, 2 set-up failed).
pub fn run(bin: &Path, out: &Path, suites: &[String]) -> i32 {
    if !daemon::binaries_present(bin) {
        eprintln!(
            "samehands-e2e: {} and {} must both be in --bin {}",
            daemon::DAEMON_EXE,
            daemon::CLI_EXE,
            bin.display()
        );
        return 2;
    }
    if let Err(e) = std::fs::create_dir_all(out) {
        eprintln!("samehands-e2e: cannot create --out {}: {e}", out.display());
        return 2;
    }
    let cfg = scenario::scenario_config();

    // The recorder hook goes in BEFORE the daemon, so the daemon's hook is newer and runs first.
    let Some(mut recorder) = Recorder::start() else {
        eprintln!("samehands-e2e: could not install the recorder hook");
        return 2;
    };

    // Stop any Same Hands already running, then start the e2e daemon and wait for its worker.
    daemon::stop_existing(bin);
    winutil::pump_messages(500);
    let mut child = match daemon::start(bin) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("samehands-e2e: could not start {}: {e}", daemon::DAEMON_EXE);
            recorder.stop();
            return 2;
        }
    };
    let supervisor_pid = child.id();
    if daemon::wait_for_worker(supervisor_pid, 10_000).is_none() {
        eprintln!("samehands-e2e: the daemon worker did not start within 10 s");
        let _ = child.kill();
        recorder.stop();
        return 2;
    }
    // Give the worker's hook a moment to install and the engine to reach Active.
    winutil::pump_messages(1500);

    let test_window = winutil::create_test_window();
    if test_window.is_null() {
        eprintln!("samehands-e2e: could not create the driver test window");
        daemon::stop_existing(bin);
        let _ = child.kill();
        recorder.stop();
        return 2;
    }

    let mut report = Report::default();
    for suite in suites {
        match suite.trim() {
            "input" => suites::input(&mut report, &cfg, &recorder, test_window),
            "windows" => suites::windows(&mut report, &cfg, &recorder),
            "safety" => suites::safety(&mut report, &cfg, &recorder),
            "recovery" => suites::recovery(&mut report, &cfg, &recorder, test_window, supervisor_pid),
            other => report.push(Check::skip(other, "suite", "unknown suite name")),
        }
    }

    // Tear down everything the driver created.
    winutil::destroy_window(test_window);
    daemon::stop_existing(bin);
    winutil::pump_messages(500);
    let _ = child.kill();
    let _ = child.wait();
    recorder.stop();

    let json = report.to_json();
    let md = report.to_markdown();
    let mut setup_failed = false;
    if let Err(e) = std::fs::write(out.join("e2e-report.json"), &json) {
        eprintln!("samehands-e2e: cannot write e2e-report.json: {e}");
        setup_failed = true;
    }
    if let Err(e) = std::fs::write(out.join("e2e-report.md"), &md) {
        eprintln!("samehands-e2e: cannot write e2e-report.md: {e}");
        setup_failed = true;
    }
    eprintln!(
        "samehands-e2e: {} passed, {} failed, {} skipped",
        report.passed(),
        report.failed(),
        report.skipped()
    );
    if setup_failed { 2 } else { report.exit_code() }
}
