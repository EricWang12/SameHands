//! samehands-host: what the programs of every system share. It knows files and the clock, no windows,
//! keyboards or services; those are in `samehands-win`, `samehands-linux` and `samehands-mac`.
#![forbid(unsafe_code)]

pub mod configio;
pub mod icon;
pub mod keyboards;
pub mod record;
pub mod switch;
pub mod watchdog;
