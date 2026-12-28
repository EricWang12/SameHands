//! samehands-core: the pure, OS-independent part of Same Hands.
//!
//! Key table, roles and chords, the compiled keymap, the normalizer and the engine state
//! machine. No OS calls; builds for `wasm32-unknown-unknown`; no allocation in `Engine::on_*`
//! after construction (scripts and notices are shared `Arc`s).
#![forbid(unsafe_code)]

pub mod binding;
pub mod chord;
pub mod config;
pub mod context;
pub mod engine;
pub mod key;
pub mod keymap;
pub mod marker;
pub mod mods;
pub mod normalize;
pub mod role;

pub use chord::{Convention, Os, OutChord, Trigger, TriggerKey};
pub use config::EngineConfig;
pub use engine::{Control, Engine, EngineEvent, OutBuf, OutOp, RunMode};
pub use key::{KEY_COUNT, Key, KeyClass, KeySet};
pub use mods::OutMods;
pub use role::{Role, RoleSet, Side};

/// Version string shared by the binaries.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
