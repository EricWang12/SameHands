//! Argument parsing and dispatch. The sandbox interlock runs first, before anything else.

use crate::interlock;
use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "samehands-e2e", version, about = "Same Hands end-to-end driver (Windows Sandbox only)")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(clap::Subcommand)]
enum Cmd {
    /// Run the end-to-end suites against the real binaries and write the report.
    Run(RunArgs),
}

#[derive(clap::Args)]
struct RunArgs {
    /// Directory containing samehandsd-e2e.exe and samehands.exe.
    #[arg(long)]
    bin: PathBuf,
    /// Directory to write e2e-report.json and e2e-report.md into.
    #[arg(long)]
    out: PathBuf,
    /// Comma-separated suites to run.
    #[arg(long, value_delimiter = ',', default_value = "input,windows,safety,recovery")]
    suite: Vec<String>,
}

/// Returns the process exit code: 0 all passed, 1 any failure, 2 refused or set-up failed.
pub fn main() -> i32 {
    // Interlock FIRST, with no override: the driver hooks the keyboard, injects input and controls
    // the elevated daemon, which is safe only inside Windows Sandbox (see `interlock::decide`).
    if interlock::check_env() == interlock::Gate::Refuse {
        eprintln!("{}", interlock::refusal_message());
        return 2;
    }
    let cli = match Cli::try_parse() {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            // clap uses stderr for real errors (usage) and stdout for --help/--version.
            return if e.use_stderr() { 2 } else { 0 };
        }
    };
    match cli.cmd {
        Cmd::Run(args) => run(&args),
    }
}

#[cfg(windows)]
fn run(args: &RunArgs) -> i32 {
    crate::runtime::run(&args.bin, &args.out, &args.suite)
}

#[cfg(not(windows))]
fn run(_args: &RunArgs) -> i32 {
    eprintln!("samehands-e2e runs only on Windows (inside Windows Sandbox).");
    2
}
