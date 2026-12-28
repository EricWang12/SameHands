//! Which window the user clicks into, and what in it has the keyboard: for adding a terminal in the
//! settings app. Nobody looks unless that app asks, and what is seen goes to the caller only.

use crate::context::app_facts;
use crate::focus::{Question, Uia};
use crate::util::ComApartment;
use crate::{apps, winops};
use samehands_config::terminals::Front;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// Watches until it is dropped.
pub struct Watch {
    seen: Receiver<Front>,
    /// Its end is the end of the thread.
    _open: Sender<()>,
}

impl Watch {
    /// The programs in `clear` are not asked what in them has the keyboard. `wake` runs after every
    /// change, on the thread that watches.
    pub fn start(clear: Vec<String>, wake: impl Fn() + Send + 'static) -> Watch {
        let ((tell, seen), (open, closed)) = (channel(), channel());
        let spawned = std::thread::Builder::new().name("ku-front".into()).spawn(move || {
            let _com = ComApartment::join();
            let mut look = Look::new(clear);
            follow(
                &closed,
                Duration::from_millis(150),
                // SAFETY: no preconditions.
                || look.at(unsafe { GetForegroundWindow() }),
                |f| {
                    let _ = tell.send(f);
                    wake();
                },
            );
        });
        if let Err(e) = spawned {
            crate::log_warn!("starting the thread that watches the window in front failed: {e}");
        }
        Watch { seen, _open: open }
    }

    /// The newest window since the last call.
    pub fn poll(&self) -> Option<Front> {
        self.seen.try_iter().last()
    }
}

/// Call `look` every `pause` until `closed` ends, and `tell` what is new. `None` is nothing new.
fn follow(
    closed: &Receiver<()>,
    pause: Duration,
    mut look: impl FnMut() -> Option<Front>,
    mut tell: impl FnMut(Front),
) {
    let mut last = None;
    loop {
        let now = look();
        if let Some(f) = &now
            && now != last
        {
            tell(f.clone());
            last = now;
        }
        if closed.recv_timeout(pause) != Err(RecvTimeoutError::Timeout) {
            return;
        }
    }
}

/// Reads a window.
struct Look {
    uia: Option<Uia>,
    clear: Vec<String>,
    browsers: Vec<String>,
    /// The program of the last window: its file, and the name its maker gave it.
    program: (String, String),
}

impl Look {
    /// On a thread that joined COM.
    fn new(clear: Vec<String>) -> Look {
        Look { uia: Uia::new(), clear, browsers: apps::browsers(), program: Default::default() }
    }

    /// `None` for windows that are no app the user could mean: our own, those of the shell, and
    /// those of programs that show windows of other apps.
    fn at(&mut self, window: HWND) -> Option<Front> {
        let pid = winops::window_pid(window);
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let facts = app_facts(window);
        // A console window is known by its class, whatever program runs in it.
        let console = facts.window_class == winops::CONSOLE_CLASS;
        if facts.exe_name.is_empty() || !console && winops::is_host(&facts.exe_name) {
            return None;
        }
        if self.program.0 != facts.exe_path {
            let name = apps::name_of(&facts.exe_path.replace('/', "\\"));
            self.program = (facts.exe_path, name);
        }
        let browser = self.browsers.contains(&facts.exe_name);
        let asked = self.uia.as_ref().filter(|_| !browser && !self.clear.contains(&facts.exe_name));
        let (control, page) =
            asked.and_then(|u| u.control(Question { window: window as isize, pid })).unwrap_or_default();
        let name = self.program.1.clone();
        Some(Front { name, exe: facts.exe_name, class: facts.window_class, control, page, browser })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> Option<Front> {
        Some(Front { name: name.into(), ..Front::default() })
    }

    #[test]
    fn only_what_is_new_is_told() {
        // The settings window itself comes to the front in between: that is no news.
        let (open, closed) = channel::<()>();
        let mut open = Some(open);
        let mut seen =
            vec![app("Kiro"), app("Kiro"), None, app("Kiro"), app("Rio"), None, app("Kiro")].into_iter();
        let mut told = Vec::new();
        let look = || {
            seen.next().unwrap_or_else(|| {
                open = None;
                None
            })
        };
        follow(&closed, Duration::ZERO, look, |f| told.push(f.name));
        assert_eq!(told, ["Kiro", "Rio", "Kiro"]);
    }

    #[test]
    fn it_ends_at_once_when_nobody_listens() {
        let (open, closed) = channel::<()>();
        let watching = std::thread::spawn(move || follow(&closed, Duration::from_secs(60), || None, |_| ()));
        std::thread::sleep(Duration::from_millis(20));
        assert!(!watching.is_finished(), "it goes on looking");
        drop(open);
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !watching.is_finished() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(watching.is_finished());
    }

    #[test]
    fn the_desktop_is_no_app() {
        use windows_sys::Win32::UI::WindowsAndMessaging::GetShellWindow;
        let mut look = Look::new(Vec::new());
        // SAFETY: no preconditions.
        let shell = unsafe { GetShellWindow() };
        assert_eq!(look.at(shell), None);
        assert_eq!(look.at(std::ptr::null_mut()), None);
    }
}
