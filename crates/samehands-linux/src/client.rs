//! What other programs of ours ask the engine.

use crate::bus::{self, ENGINE, ENGINE_PATH};
use samehands_core::Key;
use samehands_core::config::{BelowHookFacts, KeyboardProfile};
use samehands_core::normalize::Places;
use samehands_host::record::{IDLE, LINGER, Recorded, Recorder};
use samehands_host::switch::Mode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use zbus::blocking::fdo::DBusProxy;
use zbus::blocking::{Connection, MessageIterator};
use zbus::names::BusName;

#[derive(Clone)]
pub struct Engine(pub Connection);

impl Engine {
    /// What the engine says, and what it misses. `None` = it does not run.
    pub fn status(&self) -> Option<(Mode, String)> {
        // Asking a name that nobody has would wait for somebody to be started.
        let bus = DBusProxy::new(&self.0).ok()?;
        if !bus.name_has_owner(BusName::try_from(ENGINE).ok()?).ok()? {
            return None;
        }
        let answer = self.0.call_method(Some(ENGINE), ENGINE_PATH, Some(ENGINE), "Status", &()).ok()?;
        let (mode, why): (String, String) = answer.body().deserialize().ok()?;
        Some((Mode::from_name(&mode)?, why))
    }
}

/// Turns the engine's keys into a chord. Pure.
struct Keys {
    recorder: Recorder,
    places: Places,
    /// Where the user's settings put the keys.
    below: BelowHookFacts,
}

impl Keys {
    fn event(&mut self, code: u16, up: bool) -> Option<Recorded> {
        let key = Key::from_evdev(code)?;
        let input = self.places.input(key, up, 0, &self.below)?;
        if input.up && !self.recorder.holds(input.key) {
            return None; // pressed before the recording began
        }
        self.recorder.event(input.key, input.up)
    }
}

/// One recording. Dropping it gives the keyboard back.
pub struct Recording {
    events: Receiver<Recorded>,
    end: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Recording {
    /// `keyboard`, `below`: the keys in the user's settings. `wake` runs after every event.
    pub fn start(
        keyboard: KeyboardProfile,
        below: BelowHookFacts,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Recording, String> {
        let off = |e: zbus::Error| format!("Turn Same Hands on to record shortcuts. ({e})");
        let conn = bus::session().map_err(|e| e.to_string())?;
        let signals = MessageIterator::from(&conn);
        if Engine(conn.clone()).status().is_none() {
            return Err("Turn Same Hands on to record shortcuts.".into());
        }
        conn.call_method(Some(ENGINE), ENGINE_PATH, Some(ENGINE), "Record", &()).map_err(off)?;
        let (tell, events) = channel();
        let (to, keys) = channel();
        // Ends with the connection.
        let listen = move || {
            for m in signals.flatten() {
                let member = m.header().member().map(|m| m.to_string());
                let key = m.body().deserialize::<(u16, bool)>().ok();
                match (member.as_deref(), key) {
                    (Some("Key"), Some(key)) if to.send(Some(key)).is_ok() => {}
                    (Some("Stopped"), _) => break,
                    (Some("Key"), Some(_)) => break,
                    _ => {}
                }
            }
            let _ = to.send(None);
        };
        std::thread::Builder::new().name("ku-listen".into()).spawn(listen).map_err(|e| e.to_string())?;
        let end = Arc::new(AtomicBool::new(false));
        let stop = end.clone();
        let run = move || {
            let mut state = Keys { recorder: Recorder::new(keyboard), places: Places::default(), below };
            let mut last = Instant::now();
            while !stop.load(Ordering::Relaxed) && !state.recorder.finished() {
                let told = match keys.recv_timeout(Duration::from_millis(50)) {
                    Ok(Some((code, up))) => {
                        last = Instant::now();
                        state.event(code, up)
                    }
                    // The engine ended it, or is gone.
                    Ok(None) if !state.recorder.is_done() => Some(state.recorder.give_up()),
                    Ok(None) => None,
                    Err(_) if !state.recorder.is_done() && last.elapsed() > IDLE => {
                        Some(state.recorder.give_up())
                    }
                    Err(_) if state.recorder.is_done() && last.elapsed() > LINGER => break,
                    Err(_) => None,
                };
                if let Some(r) = told {
                    let _ = tell.send(r);
                    wake();
                }
            }
            let _ = conn.call_method(Some(ENGINE), ENGINE_PATH, Some(ENGINE), "StopRecording", &());
            let _ = conn.close();
        };
        let thread =
            std::thread::Builder::new().name("ku-record".into()).spawn(run).map_err(|e| e.to_string())?;
        Ok(Recording { events, end, thread: Some(thread) })
    }

    /// The next event, if there is one.
    pub fn poll(&self) -> Option<Recorded> {
        self.events.try_recv().ok()
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.end.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_config::labels::user_chord;
    use samehands_config::{AdvisoryFacts, FileKind, HostFacts, SourceFile, builtin, compile, with_builtins};
    use samehands_core::Os;

    /// The command key is recorded as itself, wherever the settings put it.
    #[test]
    fn a_chord_of_hardware_keys() {
        let text = builtin::starter(Os::Linux);
        let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, text)]);
        let out = compile(&files, &HostFacts::on(Os::Linux), &AdvisoryFacts::default(), 1, false);
        let profile = samehands_config::shortcuts::library(text, Os::Linux).keyboard;
        let below = out.config.below_hook.clone();
        let mut keys = Keys { recorder: Recorder::new(profile), places: Places::default(), below };
        // Something from before, then ⇧⌘4.
        assert_eq!(keys.event(Key::KeyA.evdev(), true), None);
        for k in [Key::MetaLeft, Key::ShiftLeft] {
            assert!(matches!(keys.event(k.evdev(), false), Some(Recorded::Holding(_))), "{k:?}");
        }
        match keys.event(Key::Digit4.evdev(), false) {
            Some(Recorded::Chord(t)) => assert_eq!(user_chord(&t), "⇧⌘4"),
            other => panic!("{other:?}"),
        }
        assert_eq!(keys.event(0x2ff, false), None, "a key without a name");
    }
}
