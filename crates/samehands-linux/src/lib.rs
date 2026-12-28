//! samehands-linux: everything of Same Hands that talks to Linux. The keyboards are taken from the kernel
//! (evdev), and what the engine decides is typed on a keyboard of our own (uinput); the desktop tells which
//! app is in front.
#![cfg(target_os = "linux")]

pub mod actions;
pub mod bus;
pub mod choice;
pub mod client;
pub mod keyboards;
pub mod logging;
pub mod login;
pub mod look;
pub mod paths;
pub mod reader;
pub mod service;
pub mod setup;
pub mod shell;
pub mod sys;
pub mod translate;
pub mod tray;
pub mod typist;
pub mod worker;
