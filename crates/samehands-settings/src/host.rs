//! Everything the window needs from the computer, behind one trait so that tests can play the computer.

mod behind;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::{Linux, snapshot as linux_snapshot};
#[cfg(target_os = "macos")]
pub use mac::{Mac, snapshot as mac_snapshot};
use samehands_config::terminals::Front;
use samehands_core::config::KeyboardProfile;
use samehands_host::keyboards::FoundKeyboard;
use samehands_host::record::Recorded;
use samehands_host::switch::{Power, Wanted};
use std::path::Path;
#[cfg(windows)]
pub use windows::{Windows, snapshot as windows_snapshot};

/// What the window calls the computer, and whether it knows it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Computer {
    /// "Windows 11".
    pub name: String,
    /// "Detected, supported".
    pub note: &'static str,
}

/// What is true about this computer right now.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Snapshot {
    pub power: Power,
    /// The engine does what the settings say, whatever else is still to do.
    pub working: bool,
    /// Another program changes the same keys: PowerToys Keyboard Manager.
    pub rival: bool,
    /// How the Apple keyboard is connected ("USB"), if there is one. A Mac does not look for it.
    pub apple_keyboard: Option<&'static str>,
    /// The connected keyboards that Same Hands can leave alone, each id once and always in the same order.
    /// Empty where the system cannot tell them apart, and while nothing runs that could.
    pub keyboards: Vec<FoundKeyboard>,
    pub computer: Computer,
}

/// Turning on or off: perhaps an admin prompt, and a few seconds of work.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Job {
    Idle,
    Running,
    Failed(String),
}

pub trait Host {
    /// `None` until the first look is done.
    fn snapshot(&self) -> Option<Snapshot>;
    /// What the current settings ask of the computer.
    fn set_wanted(&mut self, wanted: &Wanted);
    fn turn_on(&mut self);
    fn turn_off(&mut self);
    fn job(&self) -> Job;
    fn clear_job(&mut self);
    /// Open the other program that changes the same keys.
    fn open_rival(&mut self) -> Result<(), String>;
    /// The computer; on Linux, only the user's session.
    fn restart(&mut self) -> Result<(), String>;
    fn open_in_editor(&mut self, file: &Path);
    /// A page of the web, in the user's browser.
    fn open_page(&mut self, page: &str) -> Result<(), String>;
    /// The apps with a window, by name.
    fn open_apps(&mut self) -> Vec<Front>;
    /// Take the keyboard for one recording.
    fn record(&mut self, keyboard: &KeyboardProfile) -> Result<(), String>;
    fn recorded(&mut self) -> Option<Recorded>;
    /// Give the keyboard back.
    fn stop_recording(&mut self);
    /// Watch which window the user clicks into, and what in it has the keyboard. The programs in
    /// `clear` are not asked for the latter.
    fn watch_front(&mut self, clear: Vec<String>);
    /// The newest window in front since the last call. Never one of this program.
    fn front(&mut self) -> Option<Front>;
    fn stop_watching(&mut self);
}
