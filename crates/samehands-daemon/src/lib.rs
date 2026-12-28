//! samehandsd's logic, shared by the shipping `samehandsd` binary and — only with the `e2e` feature —
//! the test-only `samehandsd-e2e` binary. Keeping it here lets both binaries be thin wrappers so the
//! two targets never share a source file.
#![forbid(unsafe_code)]

/// Parse the command line and run the supervisor (default) or worker. Returns the process exit code.
#[cfg(windows)]
pub fn run() -> i32 {
    use samehands_win::{SupervisorOptions, WorkerOptions};
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut worker = false;
    let mut foreground = false;
    let mut guardian = None;
    let mut supervisor_pid = None;
    let mut config_dir = None;
    // Test-only: whether e2e input mode is on. The flag that turns it on is parsed only with the
    // `e2e` cargo feature (below), so a default build leaves this false and behaves identically.
    #[cfg(feature = "e2e")]
    let mut e2e_input = false;
    #[cfg(not(feature = "e2e"))]
    let e2e_input = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--worker" => worker = true,
            "--foreground" => {
                worker = true;
                foreground = true;
            }
            // SANDBOX TEST ONLY. Treat the e2e driver's tagged SendInput as physical input and run
            // the engine Active without a reboot. Guarded by the `e2e` feature so a shipping daemon
            // does not even recognize the flag: an elevated Same Hands that re-injected attacker-chosen
            // "physical" input could drive High-IL windows that UIPI is meant to protect, so this
            // must never exist in a build a user installs.
            #[cfg(feature = "e2e")]
            "--e2e-input" => e2e_input = true,
            "--autostart" => {}
            "--guardian" => {
                i += 1;
                guardian = args.get(i).and_then(|s| s.parse::<usize>().ok());
            }
            "--supervisor-pid" => {
                i += 1;
                supervisor_pid = args.get(i).and_then(|s| s.parse::<u32>().ok());
            }
            "--config" => {
                i += 1;
                config_dir = args.get(i).map(std::path::PathBuf::from);
            }
            "--version" => {
                println!("samehandsd {}", version());
                return 0;
            }
            "--help" | "-h" => {
                println!(
                    "samehandsd {}\n\nUsage: samehandsd [--foreground] [--config <dir>]\n\n  (no arguments)  supervisor + worker with a tray icon (what the logon task runs)\n  --foreground    run the worker alone, logging to the console (development)\n  --config <dir>  use another config root",
                    version()
                );
                return 0;
            }
            _ => {}
        }
        i += 1;
    }
    if worker {
        samehands_win::run_worker(WorkerOptions {
            foreground,
            guardian,
            supervisor_pid,
            config_dir,
            e2e_input,
        })
    } else {
        samehands_win::run_supervisor(SupervisorOptions { config_dir, e2e_input })
    }
}

/// Parse the command line and run the engine. Returns the process exit code.
#[cfg(target_os = "linux")]
pub fn run() -> i32 {
    let mut options = samehands_linux::worker::Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => options.config_dir = args.next().map(Into::into),
            "--version" => {
                println!("samehandsd {}", version());
                return 0;
            }
            _ => {
                println!(
                    "samehandsd {}\n\nUsage: samehandsd [--config <dir>]\n\nThe engine. It runs as a service: systemctl --user status samehands",
                    version()
                );
                return if arg == "--help" || arg == "-h" { 0 } else { 2 };
            }
        }
    }
    samehands_linux::worker::run(options)
}

/// Parse the command line and run the engine. Returns the process exit code.
#[cfg(target_os = "macos")]
pub fn run() -> i32 {
    let mut options = samehands_mac::worker::Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => options.config_dir = args.next().map(Into::into),
            "--for" => {
                let Some(seconds) = args.next().and_then(|s| s.parse().ok()) else {
                    eprintln!("samehandsd: --for needs a number of seconds");
                    return 2;
                };
                options.limit = Some(std::time::Duration::from_secs(seconds));
            }
            "--any-source" => options.any_source = true,
            "--self-test" => return samehands_mac::selftest::run(),
            "--version" => {
                println!("samehandsd {}", version());
                return 0;
            }
            _ => {
                println!(
                    "samehandsd {}\n\nUsage: samehandsd [--config <dir>] [--for <seconds>] [--any-source]\n       \
                     samehandsd --self-test\n\nThe engine. `samehands turn-on` runs it whenever you log in.\n\n  \
                     --for <seconds>  end by itself after this time (first tries)\n  \
                     --any-source     also change keys that a program presses (tests)\n  \
                     --self-test      press keys that do not exist, and compare what comes out",
                    version()
                );
                return if arg == "--help" || arg == "-h" { 0 } else { 2 };
            }
        }
    }
    samehands_mac::worker::run(options)
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn run() -> i32 {
    eprintln!("samehandsd does not run on this system.");
    1
}
