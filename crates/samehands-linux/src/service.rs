//! What the engine tells the settings window and the command line, over D-Bus: how it is, and the keys
//! of a shortcut that is being recorded.
//!
//! No program may read the keys that are meant for others; that is why the desktop does not let any do so,
//! and the engine must not be a way around it. So keys are only given to the program whose window is in
//! front, which would have them anyway, and only until it loses that place.

use crate::bus::{ENGINE, ENGINE_PATH};
use crate::reader::{Cmd, Recording, Shared};
use samehands_host::keyboards::FoundKeyboard;
use samehands_host::switch::Mode;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use zbus::fdo;
use zbus::message::Header;
use zbus::names::{BusName, OwnedUniqueName};
use zbus::object_server::SignalEmitter;

/// A recording ends when no key comes for this long.
const PATIENCE: Duration = Duration::from_secs(15);

/// What everybody may know.
pub struct Status {
    state: Mutex<(Mode, &'static str)>,
    /// Those that the user can choose from.
    keyboards: Mutex<Vec<FoundKeyboard>>,
    /// The process with the window in front.
    pub front: AtomicU32,
}

impl Status {
    pub fn new() -> Arc<Status> {
        Arc::new(Status {
            state: Mutex::new((Mode::Inactive, "")),
            keyboards: Mutex::default(),
            front: AtomicU32::new(0),
        })
    }

    pub fn set(&self, mode: Mode, why: &'static str) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = (mode, why);
    }

    pub fn get(&self) -> (Mode, &'static str) {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_keyboards(&self, all: Vec<FoundKeyboard>) {
        *self.keyboards.lock().unwrap_or_else(PoisonError::into_inner) = all;
    }
}

pub struct Service {
    pub status: Arc<Status>,
    pub reader: Arc<Shared>,
    /// Ends the recording that is going on.
    pub recording: Mutex<Option<Arc<AtomicBool>>>,
}

impl Service {
    fn end_recording(&self, next: Option<Arc<AtomicBool>>) {
        let old =
            std::mem::replace(&mut *self.recording.lock().unwrap_or_else(PoisonError::into_inner), next);
        if let Some(old) = old {
            old.store(true, Ordering::Relaxed);
        }
    }
}

#[zbus::interface(name = "io.github.samehands.Engine")]
impl Service {
    /// The mode (`active`, `paused`, `shadow`, `inactive`) and what is missing, if something is.
    fn status(&self) -> (String, String) {
        let (mode, why) = self.status.get();
        (mode.name().into(), why.into())
    }

    /// The keyboards that are plugged in and that the user knows of, also those that the settings leave
    /// out: what the settings call each, its name, and how many of this model there are.
    fn keyboards(&self) -> Vec<(String, String, u32)> {
        let all = self.status.keyboards.lock().unwrap_or_else(PoisonError::into_inner);
        all.iter().map(|k| (k.id.clone(), k.name.clone(), k.count as u32)).collect()
    }

    /// From now on the caller gets the keys (as signals `Key`), and nobody else, until it says
    /// `StopRecording`, loses its place in front, or no key comes for a while (signal `Stopped`).
    async fn record(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
    ) -> fdo::Result<()> {
        let caller: OwnedUniqueName =
            header.sender().ok_or_else(|| fdo::Error::Failed("who asks?".into()))?.to_owned().into();
        let bus = fdo::DBusProxy::new(conn).await?;
        let pid = bus.get_connection_unix_process_id(BusName::Unique(caller.as_ref())).await?;
        if pid != self.status.front.load(Ordering::Acquire) {
            return Err(fdo::Error::AccessDenied("only for the window in front".into()));
        }
        if self.status.get().0 == Mode::Inactive {
            return Err(fdo::Error::Failed("the keyboards are not here".into()));
        }
        let end = Arc::new(AtomicBool::new(false));
        self.end_recording(Some(end.clone()));
        let (status, reader) = (self.status.clone(), self.reader.clone());
        let goes_on = move || !end.load(Ordering::Relaxed) && status.front.load(Ordering::Acquire) == pid;
        let conn = zbus::blocking::Connection::from(conn.clone());
        let started = std::thread::Builder::new()
            .name("ku-record".into())
            .spawn(move || record(&conn, &caller, &reader, goes_on));
        started.map(drop).map_err(|e| fdo::Error::Failed(e.to_string()))
    }

    fn stop_recording(&self) {
        self.end_recording(None);
    }

    /// A key (its code in `linux/input-event-codes.h`) went down or came up.
    #[zbus(signal)]
    async fn key(emitter: &SignalEmitter<'_>, code: u16, up: bool) -> zbus::Result<()>;

    /// No more keys.
    #[zbus(signal)]
    async fn stopped(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

fn record(
    conn: &zbus::blocking::Connection,
    caller: &OwnedUniqueName,
    reader: &Shared,
    goes_on: impl Fn() -> bool + Clone + Send + 'static,
) {
    let name = Some(caller.as_str());
    let tell = |key: (u16, bool)| conn.emit_signal(name, ENGINE_PATH, ENGINE, "Key", &key).is_ok();
    let (to, keys) = channel();
    reader.send(Cmd::Record(Recording { to, goes_on: Box::new(goes_on.clone()) }));
    let bus = zbus::blocking::fdo::DBusProxy::new(conn).ok();
    let is_there = || bus.as_ref().is_some_and(|b| b.name_has_owner(caller.as_ref().into()).unwrap_or(false));
    let (mut last, mut asked) = (Instant::now(), Instant::now());
    while goes_on() && last.elapsed() < PATIENCE {
        match keys.recv_timeout(Duration::from_millis(50)) {
            Ok(key) => {
                last = Instant::now();
                // The window may have lost its place since this key was typed.
                if !goes_on() || !tell(key) {
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if asked.elapsed() > Duration::from_millis(500) {
            asked = Instant::now();
            if !is_there() {
                break;
            }
        }
    }
    // The reader notices that nobody listens any more.
    drop(keys);
    let _ = conn.emit_signal(name, ENGINE_PATH, ENGINE, "Stopped", &());
}
