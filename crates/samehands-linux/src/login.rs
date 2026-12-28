//! The user's login session (logind). Several people can be logged in to one computer, and the keyboards
//! are for the one whose desktop is on the screen. Everybody may start our engine, and it can open every
//! keyboard. So this is what keeps one user from reading what another one types: whatever cannot be found
//! out means that the keyboards are not ours.

use std::time::Duration;
use zbus::MatchRule;
use zbus::blocking::fdo::{DBusProxy, PropertiesProxy};
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::names::InterfaceName;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const LOGIND: &str = "org.freedesktop.login1";
const LOGIND_PATH: &str = "/org/freedesktop/login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

#[derive(Clone)]
pub struct Login {
    conn: Connection,
    /// The session with the desktop.
    session: OwnedObjectPath,
}

/// Before the next try, when nobody could say who is at the screen.
const AGAIN: Duration = Duration::from_secs(2);

/// One of the computer's consoles, by its number. A desktop is on one, and so is each text console.
pub type Console = u32;

/// The console that is on the screen now, from the kernel itself.
pub fn console_on_the_screen() -> Option<Console> {
    console(&std::fs::read_to_string("/sys/class/tty/tty0/active").ok()?)
}

fn console(name: &str) -> Option<Console> {
    name.trim().strip_prefix("tty")?.parse().ok()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum News {
    /// The console of the desktop, if it is on the screen.
    Screen(Option<Console>),
    /// The computer is about to sleep.
    Sleep,
}

fn property(conn: &Connection, path: &str, interface: &str, name: &str) -> zbus::Result<OwnedValue> {
    let properties = PropertiesProxy::builder(conn).destination(LOGIND)?.path(path)?.build()?;
    Ok(properties.get(InterfaceName::try_from(interface)?, name)?)
}

impl Login {
    pub fn find(conn: Connection) -> zbus::Result<Login> {
        let uid = rustix::process::getuid().as_raw();
        let user = conn.call_method(Some(LOGIND), LOGIND_PATH, Some(MANAGER), "GetUser", &(uid,))?;
        let user: OwnedObjectPath = user.body().deserialize()?;
        let display = property(&conn, &user, "org.freedesktop.login1.User", "Display")?;
        let (name, session) = <(String, OwnedObjectPath)>::try_from(display)?;
        if name.is_empty() {
            return Err(zbus::Error::Failure("the user has no desktop session".into()));
        }
        Ok(Login { conn, session })
    }

    /// The console of the desktop, if it is on the screen. logind calls a session "active" too that has no
    /// screen at all, such as one over SSH: that one has no seat. And if the computer has two seats, some
    /// of the keyboards belong to the person at the other one.
    fn screen(&self) -> zbus::Result<Option<Console>> {
        let ask = |name| property(&self.conn, &self.session, SESSION, name);
        let (seat, _) = <(String, OwnedObjectPath)>::try_from(ask("Seat")?)?;
        let console = Console::try_from(ask("VTNr")?)?;
        let seats = self.conn.call_method(Some(LOGIND), LOGIND_PATH, Some(MANAGER), "ListSeats", &())?;
        let seats: Vec<(String, OwnedObjectPath)> = seats.body().deserialize()?;
        let is_ours = matches!(seats.as_slice(), [(only, _)] if *only == seat);
        Ok((bool::try_from(ask("Active")?)? && is_ours && console != 0).then_some(console))
    }

    pub fn lock(&self) -> zbus::Result<()> {
        self.conn.call_method(Some(LOGIND), &self.session, Some(SESSION), "Lock", &())?;
        Ok(())
    }

    pub fn sleep(&self) -> zbus::Result<()> {
        // `true`: it may ask for a password.
        self.conn.call_method(Some(LOGIND), LOGIND_PATH, Some(MANAGER), "Suspend", &(true,))?;
        Ok(())
    }

    /// Tell every change, for as long as logind can be asked.
    fn watch(self, tell: &mut impl FnMut(News)) -> zbus::Result<()> {
        let bus = DBusProxy::new(&self.conn)?;
        let signals = |name| MatchRule::builder().msg_type(Type::Signal).sender(LOGIND)?.member(name);
        bus.add_match_rule(signals("PropertiesChanged")?.path(self.session.as_ref())?.build())?;
        for name in ["SeatNew", "SeatRemoved", "PrepareForSleep"] {
            bus.add_match_rule(signals(name)?.build())?;
        }
        let messages = MessageIterator::from(&self.conn);
        tell(News::Screen(self.screen()?));
        for m in messages {
            let m = m?;
            match m.header().member().map(|m| m.as_str()) {
                Some("PropertiesChanged" | "SeatNew" | "SeatRemoved") => tell(News::Screen(self.screen()?)),
                Some("PrepareForSleep") if m.body().deserialize().unwrap_or(false) => tell(News::Sleep),
                _ => {}
            }
        }
        Ok(())
    }
}

/// Tell every change, for good. Each connection is for this alone.
pub fn follow(connect: impl Fn() -> zbus::Result<Connection>, mut tell: impl FnMut(News)) {
    let mut said = String::new();
    loop {
        let end = connect().and_then(Login::find).and_then(|login| login.watch(&mut tell));
        tell(News::Screen(None));
        let why = end.err().map_or("the bus is gone".into(), |e| e.to_string());
        if why != said {
            crate::log_warn!("nobody can say who is at the screen: {why}");
            said = why;
        }
        std::thread::sleep(AGAIN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_console_has_a_number() {
        assert_eq!(console("tty2\n"), Some(2));
        for other in ["", "tty", "ttyS0", "2"] {
            assert_eq!(console(other), None, "{other}");
        }
    }
}
