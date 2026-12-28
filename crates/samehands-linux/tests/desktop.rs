//! What the engine says to the others on the bus: with the extension in GNOME Shell (a pretend one here), and
//! with our window. The bus is real.
#![cfg(target_os = "linux")]

use samehands_host::keyboards::FoundKeyboard;
use samehands_linux::bus::{ENGINE, ENGINE_PATH, SHELL, SHELL_PATH};
use samehands_linux::client::Engine;
use samehands_linux::reader::Shared;
use samehands_linux::service::{Service, Status};
use samehands_linux::setup;
use samehands_linux::shell::{self, App, News, Shell};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;
use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::zvariant::OwnedValue;

/// A bus for this test alone.
struct Bus {
    daemon: Child,
    address: String,
}

impl Bus {
    fn new() -> Bus {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdout(Stdio::piped())
            .spawn()
            .expect("needs dbus-daemon");
        let mut address = String::new();
        BufReader::new(daemon.stdout.take().unwrap()).read_line(&mut address).unwrap();
        Bus { daemon, address: address.trim().into() }
    }

    fn connect(&self) -> Connection {
        let bus = Builder::address(self.address.as_str()).unwrap();
        bus.method_timeout(Duration::from_secs(2)).build().unwrap()
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// What the extension answers.
struct Extension(&'static str);

#[zbus::interface(name = "io.github.samehands.Shell")]
impl Extension {
    fn front(&self) -> (String, u32, String) {
        (self.0.into(), 7, "An app".into())
    }

    fn keyboard(&self) -> (u32, u32) {
        (500, 30)
    }
}

/// GNOME's own list of extensions, with ours on it.
struct Extensions {
    all: bool,
    ours: bool,
}

#[zbus::interface(name = "org.gnome.Shell.Extensions")]
impl Extensions {
    fn get_extension_info(&self, uuid: &str) -> HashMap<String, OwnedValue> {
        assert_eq!(uuid, setup::EXTENSION);
        let state = if self.all && self.ours { 1.0 } else { 2.0 };
        HashMap::from([("state".into(), OwnedValue::from(state))])
    }

    fn enable_extension(&mut self, uuid: &str) -> bool {
        assert_eq!(uuid, setup::EXTENSION);
        self.ours = true;
        true
    }

    #[zbus(property)]
    fn user_extensions_enabled(&self) -> bool {
        self.all
    }

    #[zbus(property)]
    fn set_user_extensions_enabled(&mut self, on: bool) {
        self.all = on;
    }
}

/// GNOME Shell, as far as we are concerned.
struct Desktop(Connection);

impl Desktop {
    fn start(bus: &Bus) -> Desktop {
        let conn = bus.connect();
        // From here on it says no to what it does not know.
        let _ = conn.object_server();
        conn.request_name("org.gnome.Shell").unwrap();
        Desktop(conn)
    }

    fn turn_on(&self, front: &'static str) {
        self.0.object_server().at(SHELL_PATH, Extension(front)).unwrap();
        self.say("KeyboardChanged", &(500u32, 30u32));
        self.say("FrontChanged", &(front, 7u32, "An app"));
    }

    fn turn_off(&self) {
        self.0.object_server().remove::<Extension, _>(SHELL_PATH).unwrap();
        self.say("Gone", &());
    }

    fn say<B: serde::Serialize + zbus::zvariant::DynamicType>(&self, signal: &str, body: &B) {
        self.0.emit_signal(None::<&str>, SHELL_PATH, SHELL, signal, body).unwrap();
    }
}

fn watch(bus: &Bus) -> Receiver<Option<String>> {
    let (tell, news) = channel();
    let conn = bus.connect();
    std::thread::spawn(move || {
        shell::watch(conn, |n| {
            if let News::Front(app) = n {
                let _ = tell.send(app.map(|a| a.class));
            }
        })
    });
    news
}

/// The state that it ends in, when nothing more comes for a while.
fn at_last(news: &Receiver<Option<String>>) -> Option<Option<String>> {
    let mut last = None;
    while let Ok(n) = news.recv_timeout(Duration::from_millis(400)) {
        last = Some(n);
    }
    last
}

#[test]
fn an_extension_that_is_turned_off_and_on_again_is_there() {
    let bus = Bus::new();
    let desktop = Desktop::start(&bus);
    let news = watch(&bus);
    assert_eq!(at_last(&news), Some(None), "it is not there yet");
    desktop.turn_on("one");
    assert_eq!(at_last(&news), Some(Some("one".into())));
    // GNOME does this to extensions, several times in a row, while the screen is locked and unlocked.
    for _ in 0..20 {
        desktop.turn_off();
        desktop.turn_on("two");
    }
    assert_eq!(at_last(&news), Some(Some("two".into())));
    desktop.turn_off();
    assert_eq!(at_last(&news), Some(None));
}

#[test]
fn a_new_desktop_is_asked_and_one_that_ended_is_gone() {
    let bus = Bus::new();
    let first = Desktop::start(&bus);
    first.turn_on("one");
    let news = watch(&bus);
    assert_eq!(at_last(&news), Some(Some("one".into())));
    drop(first);
    assert_eq!(at_last(&news), Some(None));
    let second = Desktop::start(&bus);
    second.turn_on("two");
    assert_eq!(at_last(&news), Some(Some("two".into())));
}

#[test]
fn only_the_desktop_is_believed() {
    let bus = Bus::new();
    let desktop = Desktop::start(&bus);
    desktop.turn_on("real");
    let news = watch(&bus);
    assert_eq!(at_last(&news), Some(Some("real".into())));
    let other = Desktop(bus.connect());
    other.turn_on("pretended");
    other.turn_off();
    assert_eq!(at_last(&news), None, "nobody else is heard");
    let shell = Shell(bus.connect());
    assert_eq!(shell.front(), Some(App { class: "real".into(), pid: 7, name: "An app".into() }));
}

/// After a crash, GNOME turns every extension off, also for the logins after it.
#[test]
fn our_extension_runs_again_after_a_crash_of_the_desktop() {
    let bus = Bus::new();
    let desktop = Desktop::start(&bus);
    desktop.0.object_server().at("/org/gnome/Shell", Extensions { all: false, ours: true }).unwrap();
    let conn = bus.connect();
    assert!(setup::extensions_are_off(&conn));
    assert_eq!(setup::turn_extension_on(&conn), Ok(setup::Extension::Off), "what it was");
    assert_eq!(setup::extension(&conn), setup::Extension::On);
    assert!(!setup::extensions_are_off(&conn));
}

#[test]
fn the_window_hears_which_keyboards_there_are() {
    let bus = Bus::new();
    let (engine, status) = (bus.connect(), Status::new());
    let service =
        Service { status: status.clone(), reader: Shared::new().unwrap(), recording: Mutex::new(None) };
    engine.object_server().at(ENGINE_PATH, service).unwrap();
    let window = Engine(bus.connect());
    assert_eq!(window.keyboards(), [], "the engine does not run");
    engine.request_name(ENGINE).unwrap();
    assert_eq!(window.keyboards(), []);
    let all = [("0001:0001", "Built-in keyboard", 1), ("05ac:024f", "Apple Keyboard", 2)];
    let all = all.map(|(id, name, count)| FoundKeyboard { id: id.into(), name: name.into(), count });
    status.set_keyboards(all.to_vec());
    assert_eq!(window.keyboards(), all);
}
