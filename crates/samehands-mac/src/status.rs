//! What the engine and the other programs of Same Hands tell each other: a few small files in one folder.

use samehands_core::RunMode;
use samehands_host::record::{IDLE, LINGER};
use samehands_host::switch::Mode;
use std::fs::{self, File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The engine has it locked as long as it runs, however it ends.
const LOCK: &str = "engine.lock";
const STATUS: &str = "status";
const RECORDING: &str = "recording";

/// How the engine is, and what is missing, if something is.
pub fn state(allowed: bool, tap: bool, mode: RunMode) -> (Mode, &'static str) {
    match mode {
        _ if !allowed => (Mode::Inactive, "permission"),
        _ if !tap => (Mode::Inactive, "tap"),
        RunMode::Active => (Mode::Active, ""),
        RunMode::Shadow => (Mode::Shadow, ""),
        RunMode::Paused(_) => (Mode::Paused, ""),
    }
}

/// The engine's side.
pub struct Teller {
    folder: PathBuf,
    _lock: File,
}

impl Teller {
    /// `None`: another engine is running.
    pub fn new(folder: &Path) -> io::Result<Option<Teller>> {
        fs::create_dir_all(folder)?;
        let lock = File::create(folder.join(LOCK))?;
        // Whoever asks for the status has it for a moment.
        for _ in 0..10 {
            match lock.try_lock() {
                Ok(()) => {
                    let t = Teller { folder: folder.into(), _lock: lock };
                    t.tell(Mode::Inactive, "start")?;
                    return Ok(Some(t));
                }
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
                Err(TryLockError::Error(e)) => return Err(e),
            }
        }
        Ok(None)
    }

    /// `why`: what is missing, if something is.
    pub fn tell(&self, mode: Mode, why: &str) -> io::Result<()> {
        // Nobody reads half of it.
        let new = self.folder.join("status.new");
        fs::write(&new, format!("{} {why}", mode.name()))?;
        fs::rename(new, self.folder.join(STATUS))
    }
}

/// How the engine is, and what it misses. `None`: it does not run.
pub fn ask(folder: &Path) -> Option<(Mode, String)> {
    let lock = File::open(folder.join(LOCK)).ok()?;
    if lock.try_lock_shared().is_ok() {
        return None;
    }
    let text = fs::read_to_string(folder.join(STATUS)).ok()?;
    let (mode, why) = text.split_once(' ')?;
    Some((Mode::from_name(mode)?, why.into()))
}

/// While it is there, the window records a shortcut, and the engine lets every key in the window pass.
pub struct Mark(PathBuf);

impl Mark {
    pub fn new(folder: &Path) -> io::Result<Mark> {
        fs::create_dir_all(folder)?;
        let file = folder.join(RECORDING);
        fs::write(&file, "")?;
        Ok(Mark(file))
    }
}

impl Drop for Mark {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub fn is_recording(folder: &Path) -> bool {
    let since = fs::metadata(folder.join(RECORDING)).and_then(|m| m.modified()).map(|t| t.elapsed());
    // A window that crashed must not leave the keyboard to itself.
    since.is_ok_and(|age| age.unwrap_or_default() < IDLE + LINGER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_core::engine::pause;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let f = std::env::temp_dir().join(format!("samehands-mac-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&f);
            Folder(f)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn what_is_missing_comes_first() {
        let (active, paused) = (RunMode::Active, RunMode::Paused(pause::USER));
        assert_eq!(state(true, true, active), (Mode::Active, ""));
        assert_eq!(state(true, true, paused), (Mode::Paused, ""));
        assert_eq!(state(true, false, active), (Mode::Inactive, "tap"));
        assert_eq!(state(false, true, active), (Mode::Inactive, "permission"));
        assert_eq!(state(false, false, paused), (Mode::Inactive, "permission"));
    }

    #[test]
    fn the_engine_tells_as_long_as_it_runs() {
        let f = Folder::new("tells");
        assert_eq!(ask(&f.0), None, "there has never been one");
        let teller = Teller::new(&f.0).unwrap().unwrap();
        assert_eq!(ask(&f.0), Some((Mode::Inactive, "start".into())));
        teller.tell(Mode::Active, "").unwrap();
        assert_eq!(ask(&f.0), Some((Mode::Active, String::new())));
        teller.tell(Mode::Inactive, "permission").unwrap();
        assert_eq!(ask(&f.0), Some((Mode::Inactive, "permission".into())));
        drop(teller);
        assert_eq!(ask(&f.0), None, "last words do not count");
    }

    #[test]
    fn one_engine_is_enough() {
        let f = Folder::new("one");
        let first = Teller::new(&f.0).unwrap().unwrap();
        assert!(Teller::new(&f.0).unwrap().is_none());
        drop(first);
        assert!(Teller::new(&f.0).unwrap().is_some());
    }

    #[test]
    fn a_recording_ends_with_the_window() {
        let f = Folder::new("recording");
        assert!(!is_recording(&f.0));
        let mark = Mark::new(&f.0).unwrap();
        assert!(is_recording(&f.0));
        drop(mark);
        assert!(!is_recording(&f.0));
        // The window did not come to its end.
        let mark = std::mem::ManuallyDrop::new(Mark::new(&f.0).unwrap());
        let long_ago = std::time::SystemTime::now() - Duration::from_secs(60);
        File::options().write(true).open(&mark.0).unwrap().set_modified(long_ago).unwrap();
        assert!(!is_recording(&f.0));
    }
}
