//! samehands-e2e: a **test-only** end-to-end driver that runs the real Same Hands binaries
//! (`samehandsd-e2e.exe`, `samehands.exe`) on a live Windows input stack and checks that the keys,
//! window operations, file-deletion safety rows and crash recovery behave as the pure engine
//! predicts.
//!
//! It is safe only inside **Windows Sandbox** (a disposable VM): it installs a global keyboard
//! hook, injects synthetic input, and starts/kills the elevated daemon. Those actions on a real
//! machine would disturb the user's session, so [`interlock`] refuses to run anywhere but the
//! sandbox account, with no override.
//!
//! The crate is split so that `cargo test` touches only pure logic — DSL translation, event
//! rendering, stream comparison, the report format, the window-cycle plan, and the sandbox
//! interlock. Nothing under `#[cfg(test)]` hooks, injects or opens a window; all of that lives in
//! the Windows-only [`runtime`] module, which runs only inside the sandbox.

pub mod cli;
pub mod interlock;
pub mod plan;
pub mod render;
pub mod report;
pub mod scenario;

#[cfg(windows)]
pub mod runtime;

/// Entry point used by the binary. Returns the process exit code.
pub fn cli_main() -> i32 {
    cli::main()
}
