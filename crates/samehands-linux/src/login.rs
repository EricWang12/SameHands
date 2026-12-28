//! The user's login session (logind). Several people can be logged in to one computer, and the keyboards
//! are for the one whose desktop is on the screen.

use zbus::MatchRule;
use zbus::blocking::fdo::{DBusProxy, PropertiesProxy};
use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::names::InterfaceName;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

const LOGIND: &str = "org.freedesktop.login1";
const MANAGER: &str = "org.freedesktop.login1.Manager";
const SESSION: &str = "org.freedesktop.login1.Session";

#[derive(Clone)]
pub struct Login {
    conn: Connection,
    /// The session with the desktop.
    session: OwnedObjectPath,
}

pub enum News {
    /// Whether the desktop is on the screen.
    Active(bool),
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
        let path = "/org/freedesktop/login1";
        let user = conn.call_method(Some(LOGIND), path, Some(MANAGER), "GetUser", &(uid,))?;
        let user: OwnedObjectPath = user.body().deserialize()?;
        let display = property(&conn, &user, "org.freedesktop.login1.User", "Display")?;
        let (name, session) = <(String, OwnedObjectPath)>::try_from(display)?;
        if name.is_empty() {
            return Err(zbus::Error::Failure("the user has no desktop session".into()));
        }
        Ok(Login { conn, session })
    }

    pub fn is_active(&self) -> bool {
        // If it cannot be asked, nobody else waits for the keyboards either.
        property(&self.conn, &self.session, SESSION, "Active")
            .and_then(|v| Ok(bool::try_from(v)?))
            .unwrap_or(true)
    }

    pub fn lock(&self) -> zbus::Result<()> {
        self.conn.call_method(Some(LOGIND), &self.session, Some(SESSION), "Lock", &())?;
        Ok(())
    }

    pub fn sleep(&self) -> zbus::Result<()> {
        let path = "/org/freedesktop/login1";
        // `true`: it may ask for a password.
        self.conn.call_method(Some(LOGIND), path, Some(MANAGER), "Suspend", &(true,))?;
        Ok(())
    }

    /// Tell every change, for as long as the bus is there. The connection is for this alone.
    pub fn watch(self, mut tell: impl FnMut(News)) -> zbus::Result<()> {
        let bus = DBusProxy::new(&self.conn)?;
        let signals = |name| MatchRule::builder().msg_type(Type::Signal).sender(LOGIND)?.member(name);
        bus.add_match_rule(signals("PropertiesChanged")?.path(self.session.as_ref())?.build())?;
        bus.add_match_rule(signals("PrepareForSleep")?.build())?;
        let messages = MessageIterator::from(&self.conn);
        tell(News::Active(self.is_active()));
        for m in messages {
            let m = m?;
            match m.header().member().map(|m| m.as_str()) {
                Some("PropertiesChanged") => tell(News::Active(self.is_active())),
                Some("PrepareForSleep") if m.body().deserialize().unwrap_or(false) => tell(News::Sleep),
                _ => {}
            }
        }
        Ok(())
    }
}
