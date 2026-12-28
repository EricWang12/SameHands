//! What is no key: windows, the lock screen, sleep. One thread, because the desktop may take its time to
//! answer, and typing must not wait for it.

use crate::bus;
use crate::login::Login;
use crate::reader::Shared;
use crate::shell::Shell;
use crate::sys::LED_NUM_LOCK;
use crate::translate::Work;
use samehands_core::Key;
use samehands_core::binding::{AppOp, Call, SameHandsOp, SysCmd};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::thread::JoinHandle;

/// Programs that show what runs, the best one first.
const TASK_MANAGERS: [&str; 4] = [
    "net.nokyan.Resources.desktop",
    "org.gnome.SystemMonitor.desktop",
    "gnome-system-monitor.desktop",
    "io.missioncenter.MissionCenter.desktop",
];

pub struct Actions {
    pub shell: Shell,
    pub login: Option<Login>,
    pub shared: Arc<Shared>,
    pub work: Sender<Work>,
}

/// The name of an action in the extension.
fn deed(call: Call) -> Option<&'static str> {
    Some(match call {
        Call::Syscommand(SysCmd::Minimize) => "minimize",
        Call::Syscommand(SysCmd::MaximizeToggle) => "maximize_toggle",
        Call::Syscommand(SysCmd::FullscreenToggle) => "fullscreen_toggle",
        Call::Syscommand(SysCmd::Close) => "close",
        Call::App(AppOp::Quit) => "quit_app",
        Call::App(AppOp::CloseWindows) => "close_app_windows",
        Call::App(AppOp::Hide) => "hide_app",
        Call::App(AppOp::HideOthers) => "hide_others",
        Call::App(AppOp::MinimizeWindows) => "minimize_app_windows",
        Call::App(AppOp::CycleWindows { reverse: false }) => "cycle_app_windows",
        Call::App(AppOp::CycleWindows { reverse: true }) => "cycle_app_windows_back",
        Call::Lock | Call::EnsureNumLock | Call::SameHands(_) | Call::Sleep | Call::TaskManager => {
            return None;
        }
    })
}

impl Actions {
    fn execute(&self, call: Call, own: &mut impl FnMut(SameHandsOp)) {
        let login = |what: fn(&Login) -> zbus::Result<()>| match self.login.as_ref().map(what) {
            Some(Ok(())) => {}
            Some(Err(e)) => crate::log_warn!("{call:?} failed: {e}"),
            None => crate::log_warn!("{call:?}: no login session"),
        };
        match call {
            Call::SameHands(op) => own(op),
            Call::Lock => login(Login::lock),
            Call::Sleep => login(Login::sleep),
            Call::TaskManager => {
                if !self.shell.open(&TASK_MANAGERS) {
                    crate::log_warn!("no task manager is installed");
                }
            }
            Call::EnsureNumLock if self.shared.light(LED_NUM_LOCK) => {}
            Call::EnsureNumLock => {
                let code = Key::NumLock.evdev();
                for down in [true, false] {
                    let _ = self.work.send(Work::Key { code, down });
                }
            }
            Call::Syscommand(_) | Call::App(_) => {
                deed(call).map(|d| self.shell.act(d));
            }
        }
    }

    pub fn start(
        self,
        calls: Receiver<Call>,
        mut own: impl FnMut(SameHandsOp) + Send + 'static,
    ) -> std::io::Result<JoinHandle<()>> {
        std::thread::Builder::new()
            .name("ku-actions".into())
            .spawn(move || calls.into_iter().for_each(|c| self.execute(c, &mut own)))
    }
}

/// Show a notice in the desktop's way.
pub fn notify(conn: &zbus::blocking::Connection, title: &str, text: &str) {
    let (name, path) = ("org.freedesktop.Notifications", "/org/freedesktop/Notifications");
    let hints =
        std::collections::HashMap::from([("desktop-entry", zbus::zvariant::Value::from("samehands"))]);
    let body = ("Same Hands", 0u32, "samehands", title, text, [""; 0].as_slice(), hints, -1i32);
    if let Err(e) = conn.call_method(Some(name), path, Some(name), "Notify", &body) {
        crate::log_warn!("the notice \"{title}\" was not shown: {e}");
    }
}

/// A connection for the actions alone, so that nobody waits for an answer that is for another.
pub fn login() -> Option<Login> {
    bus::system()
        .and_then(Login::find)
        .inspect_err(|e| crate::log_warn!("the login session is not known: {e}"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The extension knows every name, and no other.
    #[test]
    fn the_extension_can_do_it_all() {
        let js = include_str!("../../../packaging/linux/samehands@samehands.github.io/extension.js");
        let deeds = js.split_once("const DEEDS = {").unwrap().1.split_once("\n};").unwrap().0;
        let known: Vec<&str> = deeds
            .lines()
            .filter_map(|l| l.strip_prefix("    ")?.split_once(": window"))
            .map(|l| l.0)
            .collect();
        let app = [
            AppOp::Quit,
            AppOp::CloseWindows,
            AppOp::Hide,
            AppOp::HideOthers,
            AppOp::MinimizeWindows,
            AppOp::CycleWindows { reverse: false },
            AppOp::CycleWindows { reverse: true },
        ];
        let sys = [SysCmd::Minimize, SysCmd::MaximizeToggle, SysCmd::FullscreenToggle, SysCmd::Close];
        let calls = app.map(Call::App).into_iter().chain(sys.map(Call::Syscommand));
        let mut names: Vec<&str> = calls.map(|c| deed(c).unwrap()).collect();
        let mut known = known;
        known.sort();
        names.sort();
        assert_eq!(names, known);
        for name in [bus::SHELL, bus::SHELL_PATH] {
            assert!(js.contains(&format!("= '{name}'")), "{name}");
        }
    }
}
