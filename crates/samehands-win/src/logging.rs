//! Lossy, non-blocking file log (design §7.6). Privacy rule: callers never log typed text, only
//! states, chord shapes, app ids and our own messages.

use std::io::Write;
use std::sync::OnceLock;
use std::sync::mpsc::{SyncSender, TrySendError, sync_channel};

static LOG: OnceLock<SyncSender<String>> = OnceLock::new();
static ECHO: OnceLock<bool> = OnceLock::new();

/// Start the logger thread. `echo` also prints to stderr (dev mode).
pub fn init(prefix: &str, echo: bool) {
    let _ = ECHO.set(echo);
    let (tx, rx) = sync_channel::<String>(1024);
    if LOG.set(tx).is_err() {
        return;
    }
    let dir = crate::paths::log_dir();
    let prefix = prefix.to_string();
    let _ = std::thread::Builder::new().name("ku-log".into()).spawn(move || {
        let _ = std::fs::create_dir_all(&dir);
        prune(&dir, &prefix, 7);
        let mut day = String::new();
        let mut file: Option<std::fs::File> = None;
        while let Ok(line) = rx.recv() {
            let today = date_string();
            if today != day || file.is_none() {
                day = today.clone();
                file = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(dir.join(format!("{prefix}-{today}.log")))
                    .ok();
            }
            if let Some(f) = file.as_mut() {
                let _ = writeln!(f, "{line}");
            }
        }
    });
}

fn prune(dir: &std::path::Path, prefix: &str, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<_> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".log"))
        })
        .collect();
    files.sort();
    while files.len() > keep {
        let p = files.remove(0);
        let _ = std::fs::remove_file(p);
    }
}

fn date_string() -> String {
    let secs = crate::util::unix_now() as i64;
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}{m:02}{d:02}")
}

fn time_string() -> String {
    let secs = crate::util::unix_now() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", rem / 3600, (rem / 60) % 60, rem % 60)
}

/// Howard Hinnant's days-from-civil inverse.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn log(level: &str, msg: &str) {
    let line = format!("{} {level:<5} {msg}", time_string());
    if ECHO.get().copied().unwrap_or(false) {
        eprintln!("{line}");
    }
    if let Some(tx) = LOG.get() {
        match tx.try_send(line) {
            Ok(()) | Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
        }
    }
}

#[macro_export]
macro_rules! log_info {
    ($($t:tt)*) => { $crate::logging::log("INFO", &format!($($t)*)) };
}
#[macro_export]
macro_rules! log_warn {
    ($($t:tt)*) => { $crate::logging::log("WARN", &format!($($t)*)) };
}
#[macro_export]
macro_rules! log_error {
    ($($t:tt)*) => { $crate::logging::log("ERROR", &format!($($t)*)) };
}

#[cfg(test)]
mod tests {
    #[test]
    fn civil() {
        assert_eq!(super::civil_from_days(0), (1970, 1, 1));
        assert_eq!(super::civil_from_days(20_399), (2025, 11, 7));
    }
}
