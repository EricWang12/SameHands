//! The log: standard error, which systemd keeps in the journal (`journalctl --user -u samehands`). Never a
//! key: what was typed is nobody's business.

pub fn log(level: Level, msg: &str) {
    // The number in front is what the journal sorts by.
    let number = if std::env::var_os("JOURNAL_STREAM").is_some() { level.number() } else { "" };
    eprintln!("{number}{msg}");
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Error,
    Warn,
    Info,
}

impl Level {
    fn number(self) -> &'static str {
        match self {
            Level::Error => "<3>",
            Level::Warn => "<4>",
            Level::Info => "<6>",
        }
    }
}

#[macro_export]
macro_rules! log_info {
    ($($t:tt)*) => { $crate::logging::log($crate::logging::Level::Info, &format!($($t)*)) };
}
#[macro_export]
macro_rules! log_warn {
    ($($t:tt)*) => { $crate::logging::log($crate::logging::Level::Warn, &format!($($t)*)) };
}
#[macro_export]
macro_rules! log_error {
    ($($t:tt)*) => { $crate::logging::log($crate::logging::Level::Error, &format!($($t)*)) };
}
