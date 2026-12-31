//! samehands-win: the Windows backend. The only crate with FFI (`windows-sys`); every `unsafe`
//! block carries a `// SAFETY:` comment.
//!
//! Threads in the worker (design §4.2): T0 main (hidden window, tray, Raw Input counts, session
//! and power notifications, watchdog), T1 hook (engine + echo barrier), T2 injector, T3 actions,
//! T4 context (with a thread that asks apps where the keyboard is, once one of them has a terminal
//! in it), T5 config.
#![cfg(windows)]

#[macro_use]
pub mod logging;

pub mod actions;
pub mod apps;
pub mod barrier;
pub mod browser;
pub mod capture;
pub mod coexist;
pub mod configio;
pub mod context;
pub mod devices;
pub mod elevate;
pub mod engine_state;
pub mod focus;
pub mod front;
pub mod guardian;
pub mod paths;
pub mod registry;
pub mod runtime;
pub mod scancode_map;
pub mod settings_window;
pub mod setup_ops;
pub mod shared_folder;
pub mod supervisor;
pub mod switch;
pub mod task;
pub mod tray;
pub mod util;
pub mod winops;
pub mod worker;

pub use supervisor::{SupervisorOptions, run_supervisor};
pub use worker::{WorkerOptions, run_worker};
