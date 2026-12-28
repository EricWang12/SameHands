//! Whether the desktop is dark, so that our window can be too.

use crate::bus;
use zbus::MatchRule;
use zbus::blocking::MessageIterator;
use zbus::message::Type;
use zbus::zvariant::{OwnedValue, Value};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const SETTING: (&str, &str) = ("org.freedesktop.appearance", "color-scheme");

/// Tell it now, and again after every change, on a thread of its own. A desktop that does not know is light.
pub fn watch(tell: impl Fn(bool) + Send + 'static) {
    std::thread::spawn(move || {
        let follow = || -> zbus::Result<()> {
            let conn = bus::session()?;
            let changes = MatchRule::builder()
                .msg_type(Type::Signal)
                .sender(PORTAL)?
                .interface(SETTINGS)?
                .member("SettingChanged")?
                .add_arg(SETTING.0)?
                .add_arg(SETTING.1)?
                .build();
            let changes = MessageIterator::for_match_rule(changes, &conn, None)?;
            let now = conn.call_method(Some(PORTAL), PATH, Some(SETTINGS), "Read", &SETTING)?;
            let now: OwnedValue = now.body().deserialize()?;
            tell(is_dark(&now));
            for m in changes {
                let m = m?;
                let (_, _, now): (String, String, OwnedValue) = m.body().deserialize()?;
                tell(is_dark(&now));
            }
            Ok(())
        };
        if follow().is_err() {
            tell(false);
        }
    });
}

/// 1 = dark, 2 = light, 0 = the user did not say.
fn is_dark(value: &Value) -> bool {
    match value {
        Value::Value(inner) => is_dark(inner),
        Value::U32(1) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_dark_desktop_is_dark() {
        let wrapped = |v: Value<'static>| Value::Value(Box::new(v));
        assert!(is_dark(&wrapped(1u32.into())) && is_dark(&1u32.into()));
        assert!(!is_dark(&wrapped(0u32.into())) && !is_dark(&2u32.into()) && !is_dark(&"dark".into()));
    }
}
