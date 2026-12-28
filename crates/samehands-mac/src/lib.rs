//! samehands-mac: everything of Same Hands that talks to macOS. An event tap takes the keys and gives back
//! what the engine makes of them; the workspace tells which app is in front.
//!
//! This is a template: it compiles, and what needs no Mac is tested, but nobody has run it on one yet.
//! `docs/mac.md` says what to check first.

pub mod event;
pub mod hands;
pub mod line;
pub mod paths;
pub mod pretend;
pub mod record;
#[cfg(target_os = "macos")]
pub mod selftest;
pub mod setup;
pub mod status;
#[cfg(target_os = "macos")]
pub mod sys;
pub mod translate;
#[cfg(target_os = "macos")]
pub mod worker;
