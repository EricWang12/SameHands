//! What the desktop knows: which app is in front, and what it can do to windows. GNOME Shell tells
//! nobody by itself; our extension in it does (`packaging/linux`).

use crate::bus::{GNOME, SHELL, SHELL_PATH};
use crate::sys::Repeat;
use samehands_core::context::AppFacts;
use serde::Serialize;
use serde::de::DeserializeOwned;
use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::names::{BusName, OwnedUniqueName};
use zbus::zvariant::DynamicType;
use zbus::{MatchRule, Message};

/// An app with a window.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct App {
    /// How the app calls its windows, such as `org.gnome.Nautilus`.
    pub class: String,
    /// 0 = not known.
    pub pid: u32,
    /// The name that a person sees.
    pub name: String,
}

impl From<(String, u32, String)> for App {
    fn from((class, pid, name): (String, u32, String)) -> App {
        App { class, pid, name }
    }
}

impl App {
    /// What the settings can ask for.
    pub fn facts(&self) -> AppFacts {
        let exe = std::fs::read_link(format!("/proc/{}/exe", self.pid)).unwrap_or_default();
        let exe = exe.to_string_lossy().to_lowercase();
        // The program was updated while it runs.
        let exe = exe.strip_suffix(" (deleted)").unwrap_or(&exe);
        AppFacts {
            exe_name: exe.rsplit('/').next().unwrap_or_default().into(),
            exe_path: exe.into(),
            window_class: self.class.to_lowercase(),
            ..Default::default()
        }
    }
}

/// The extension. It is a part of the shell, so the shell is asked and nobody else: another program could
/// say that whatever it likes is in front.
#[derive(Clone)]
pub struct Shell(pub Connection);

impl Shell {
    fn owner(&self) -> Option<OwnedUniqueName> {
        DBusProxy::new(&self.0).ok()?.get_name_owner(BusName::try_from(GNOME).ok()?).ok()
    }

    pub fn is_here(&self) -> bool {
        self.owner().is_some()
    }

    fn ask<B, R>(&self, method: &str, body: &B) -> Option<R>
    where
        B: Serialize + DynamicType,
        R: DeserializeOwned + zbus::zvariant::Type,
    {
        let owner = self.owner()?;
        let answer = self.0.call_method(Some(owner.as_str()), SHELL_PATH, Some(SHELL), method, body);
        answer
            .and_then(|m| m.body().deserialize())
            .inspect_err(|e| crate::log_warn!("the desktop did not answer {method}: {e}"))
            .ok()
    }

    pub fn front(&self) -> Option<App> {
        self.ask::<_, (String, u32, String)>("Front", &()).map(App::from)
    }

    /// The apps that have a window.
    pub fn apps(&self) -> Vec<App> {
        self.ask::<_, Vec<(String, u32, String)>>("Apps", &()).into_iter().flatten().map(App::from).collect()
    }

    pub fn keyboard(&self) -> Option<Repeat> {
        self.ask::<_, (u32, u32)>("Keyboard", &()).map(|(delay, interval)| [delay, interval])
    }

    /// Do something to the window in front, or to those of its app. The names are those of the actions in
    /// the settings (`builtin = "…"`).
    pub fn act(&self, what: &str) -> bool {
        self.ask("Do", &(what,)).unwrap_or(false)
    }

    /// Bring the windows of a program over the others, without giving them the keyboard. A program cannot
    /// do that by itself.
    pub fn raise(&self, pid: u32) {
        let _: Option<()> = self.ask("Raise", &(pid,));
    }

    /// Open the first of these apps that is installed. One that runs comes to the front.
    pub fn open(&self, desktop_files: &[&str]) -> bool {
        self.ask("Open", &(desktop_files,)).unwrap_or(false)
    }
}

pub enum News {
    /// The app in front; without an extension there is none.
    Front(Option<App>),
    Keyboard(Repeat),
}

/// Tell what is in front now, and every change, for as long as the bus is there. `conn` is for this alone.
pub fn watch(conn: Connection, mut tell: impl FnMut(News)) -> zbus::Result<()> {
    let bus = DBusProxy::new(&conn)?;
    let signals = || MatchRule::builder().msg_type(Type::Signal);
    bus.add_match_rule(signals().interface(SHELL)?.path(SHELL_PATH)?.build())?;
    let owners = signals().sender("org.freedesktop.DBus")?.member("NameOwnerChanged")?;
    bus.add_match_rule(owners.arg(0, GNOME)?.build())?;
    let messages = MessageIterator::from(&conn);
    let shell = Shell(conn);
    let mut owner = None;
    let look = |owner: &mut Option<OwnedUniqueName>, tell: &mut dyn FnMut(News)| {
        *owner = shell.owner();
        let front = shell.front();
        let keyboard = front.as_ref().and_then(|_| shell.keyboard());
        tell(News::Front(front));
        keyboard.into_iter().for_each(|r| tell(News::Keyboard(r)));
    };
    look(&mut owner, &mut tell);
    for m in messages {
        let m = m?;
        let header = m.header();
        let member = header.member().map(|m| m.as_str());
        match member {
            Some("NameOwnerChanged") => look(&mut owner, &mut tell),
            _ if header.sender().map(|s| s.as_str()) != owner.as_ref().map(|o| o.as_str()) => {}
            Some("FrontChanged") => tell(News::Front(read::<(String, u32, String)>(&m).map(App::from))),
            Some("KeyboardChanged") => {
                read::<(u32, u32)>(&m).into_iter().for_each(|(d, i)| tell(News::Keyboard([d, i])))
            }
            // GNOME turns extensions off and on again while the screen is locked and unlocked.
            Some("Gone") => tell(News::Front(None)),
            _ => {}
        }
    }
    Ok(())
}

fn read<R: DeserializeOwned + zbus::zvariant::Type>(m: &Message) -> Option<R> {
    m.body().deserialize().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_settings_can_ask_for() {
        let me = App { class: "Org.Gnome.Ptyxis".into(), pid: std::process::id(), name: "Terminal".into() };
        let facts = me.facts();
        assert_eq!(facts.window_class, "org.gnome.ptyxis");
        assert!(facts.exe_path.ends_with(&facts.exe_name) && facts.exe_name.starts_with("samehands"));
        assert_eq!(App::default().facts(), AppFacts::default());
    }
}
