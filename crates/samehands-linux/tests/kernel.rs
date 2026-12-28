//! The engine between two keyboards of the kernel: one that a "person" types on, and ours. The tests need
//! the right to make keyboards, so they only run when asked to:
//!
//! ```sh
//! sudo modprobe -a uinput evdev
//! sudo -E cargo test -p samehands-linux --test kernel -- --ignored
//! ```
#![cfg(target_os = "linux")]

use rustix::fd::OwnedFd;
use rustix::fs::{Mode, OFlags, open};
use rustix::thread::{CapabilitySet, capabilities, set_capabilities};
use samehands_config::{AdvisoryFacts, FileKind, HostFacts, SourceFile, compile, with_builtins};
use samehands_core::{Control, EngineConfig, Os};
use samehands_linux::keyboards::{Keyboard, Plugged};
use samehands_linux::reader::{self, Cmd, Count, News, Options, Recording, Shared};
use samehands_linux::sys::{self, BUS_USB, Event, Id, Rights, kind};
use samehands_linux::translate::Work;
use samehands_linux::typist::{Told, Typist};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

const A: u16 = 30;
const C: u16 = 46;
const LEFT_CTRL: u16 = 29;
const LEFT_ALT: u16 = 56;
const LEFT_META: u16 = 125;
const CAPS_LOCK: u16 = 58;
const F5: u16 = 63;

/// What the keyboards of the tests are known by. The computer can have others: a virtual one often has one
/// built in.
const OURS: Id = Id { bus: BUS_USB, vendor: 1, product: 2, version: 3 };
/// Another product, and what the settings call it.
const OTHER: Id = Id { product: 0xab, ..OURS };
const OTHER_ID: &str = "0001:00ab";

/// Every test here sees the keyboards of the others.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The console on the screen. Ours is 1.
static SCREEN: AtomicU32 = AtomicU32::new(1);

fn wait_for<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        if let Some(found) = look() {
            return found;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("waited in vain: {what}");
}

/// `/dev/input/event7` for `input12`.
fn node(device: &str) -> PathBuf {
    let folder = PathBuf::from("/sys/class/input").join(device);
    let name = wait_for("the device's file", || {
        let mut names = std::fs::read_dir(&folder).ok()?.flatten().map(|e| e.file_name());
        names.find(|n| n.to_string_lossy().starts_with("event"))
    });
    let path = PathBuf::from("/dev/input").join(name);
    wait_for("the device's file", || path.exists().then_some(()));
    path
}

/// A keyboard on the desk.
struct Desk {
    fd: OwnedFd,
    path: PathBuf,
}

impl Desk {
    fn new(name: &str) -> Desk {
        Desk::with(name, OURS, &[])
    }

    fn other(name: &str) -> Desk {
        Desk::with(name, OTHER, &[])
    }

    fn with(name: &str, id: Id, more: &[(u16, Vec<u16>)]) -> Desk {
        let fd = open("/dev/uinput", OFlags::RDWR | OFlags::NONBLOCK, Mode::empty()).unwrap();
        let mut events =
            vec![(kind::KEY, (1..=248).collect()), (kind::LED, vec![0, 1, 2]), (kind::REP, vec![])];
        events.extend_from_slice(more);
        sys::create(&fd, name, id, &events).unwrap();
        let path = node(&sys::created_as(&fd).unwrap());
        Desk { fd, path }
    }

    fn key(&self, code: u16, value: i32) {
        sys::write(&self.fd, &[Event::new(kind::KEY, code, value)]).unwrap();
    }

    fn tap(&self, code: u16) {
        self.key(code, 1);
        self.key(code, 0);
    }
}

/// Reads a device like the desktop does.
struct Screen(OwnedFd);

impl Screen {
    fn of(path: &PathBuf) -> Screen {
        Screen(open(path, OFlags::RDWR | OFlags::NONBLOCK, Mode::empty()).unwrap())
    }

    fn events(&self) -> Vec<Event> {
        let mut buf = [0; sys::EVENT_SIZE * 256];
        let n = rustix::io::read(&self.0, &mut buf).unwrap_or(0);
        buf[..n].as_chunks().0.iter().map(Event::from_bytes).filter(|e| e.kind != kind::SYN).collect()
    }

    /// The keys that arrive until `n` of them are there, such as `+30 -30`.
    fn keys(&self, n: usize) -> String {
        let mut all = Vec::new();
        let start = Instant::now();
        while all.len() < n && start.elapsed() < Duration::from_secs(2) {
            all.extend(self.events().into_iter().filter(|e| e.kind == kind::KEY));
            std::thread::sleep(Duration::from_millis(2));
        }
        text(&all)
    }

    /// Nothing arrives.
    fn stays_empty(&self) {
        std::thread::sleep(Duration::from_millis(80));
        assert_eq!(self.events(), []);
    }

    /// All the keys that arrive in a while.
    fn all(&self) -> String {
        std::thread::sleep(Duration::from_millis(80));
        text(&self.events().into_iter().filter(|e| e.kind == kind::KEY).collect::<Vec<_>>())
    }
}

fn text(events: &[Event]) -> String {
    let sign = |v: i32| ["-", "+", "*"][v as usize];
    events.iter().map(|e| format!("{}{}", sign(e.value), e.code)).collect::<Vec<_>>().join(" ")
}

struct Program {
    shared: Arc<Shared>,
    /// What the desktop gets from us.
    screen: Screen,
    news: Receiver<News>,
    told: Receiver<Told>,
    work: Sender<Work>,
    threads: Vec<std::thread::JoinHandle<()>>,
}

impl Drop for Program {
    fn drop(&mut self) {
        self.shared.send(Cmd::End);
        let _ = self.threads.remove(0).join();
        let _ = self.work.send(Work::End);
        let _ = self.threads.remove(0).join();
    }
}

fn config(settings: &str) -> Arc<EngineConfig> {
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, settings)]);
    compile(&files, &HostFacts::on(Os::Linux), &AdvisoryFacts::default(), 1, false).config
}

impl Program {
    fn start(settings: &str) -> Program {
        let rights = Rights::put_away().unwrap();
        let shared = Shared::new(|| Some(SCREEN.load(Ordering::Relaxed))).unwrap();
        SCREEN.store(1, Ordering::Relaxed);
        shared.console.store(1, Ordering::Relaxed);
        let typist = Typist::new(shared.clone(), rights, false).unwrap();
        let screen = Screen::of(&node(&typist.device().unwrap()));
        let ((work, todo), (tell, news), (tell2, told)) = (channel(), channel(), channel());
        let options = Options { only: Some(&[OURS, OTHER]), settle_ms: 0 };
        let tell = move |n| drop(tell.send(n));
        let keys =
            reader::start(shared.clone(), config(settings), rights, &typist, work.clone(), options, tell)
                .unwrap();
        let types = typist.start(todo, move |t| drop(tell2.send(t))).unwrap();
        Program { shared, screen, news, told, work, threads: vec![keys, types] }
    }

    fn take(&self) {
        self.shared.send(Cmd::Take(true));
    }

    /// Wait until the keyboards are like this.
    fn keyboards(&self, are: impl Fn(&Count) -> bool) -> Count {
        loop {
            let news =
                self.news.recv_timeout(Duration::from_secs(2)).expect("the keyboards are never like that");
            if let News::Keyboards(c) = news
                && are(&c)
            {
                return c;
            }
        }
    }

    /// Wait until so many keyboards are ours.
    fn has(&self, n: usize) -> Count {
        self.keyboards(|c| c.taken == n)
    }

    /// The keys go there from now on.
    fn record(&self, goes_on: impl Fn() -> bool + Send + 'static) -> Receiver<(u16, bool)> {
        let (to, recorded) = channel();
        self.shared.send(Cmd::Record(Recording { to, goes_on: Box::new(goes_on) }));
        recorded
    }

    fn leave_out(&self, ids: &[&str]) {
        self.shared.send(Cmd::LeaveOut(ids.iter().map(|id| id.to_string()).collect()));
    }

    /// Wait until these are plugged in: name, what the settings call it, and whether it was typed on.
    fn plugged(&self, are: &[(&str, &str, bool)]) {
        let mut last = Vec::new();
        while last != are.iter().map(|(n, id, t)| (n.to_string(), id.to_string(), *t)).collect::<Vec<_>>() {
            match self.news.recv_timeout(Duration::from_secs(2)) {
                Ok(News::Plugged(all)) => {
                    last = all.into_iter().map(|Plugged { id, name, typed, .. }| (name, id, typed)).collect();
                    last.sort();
                }
                Ok(_) => {}
                Err(_) => panic!("never plugged in like that, but {last:?}"),
            }
        }
    }
}

#[test]
#[ignore = "needs /dev/uinput"]
fn what_is_typed_arrives_changed_and_only_from_us() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.keyboards(|c| c.found == 1);
    let original = Screen::of(&desk.path);
    desk.tap(A);
    assert_eq!(original.keys(2), "+30 -30", "nobody took it yet");
    program.take();
    program.has(1);
    desk.key(LEFT_META, 1);
    desk.tap(C);
    desk.key(LEFT_META, 0);
    assert_eq!(
        program.screen.keys(4),
        "+97 +46 -46 -97",
        "⌘C is Ctrl+C, and the first letter is not typed twice"
    );
    original.stays_empty();
    drop(program);
    desk.tap(A);
    assert_eq!(original.keys(2), "+30 -30", "the keyboard is as it was before");
}

#[test]
#[ignore = "needs /dev/uinput"]
fn it_waits_until_no_key_is_down() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.keyboards(|c| c.found == 1);
    let original = Screen::of(&desk.path);
    desk.key(LEFT_CTRL, 1);
    program.take();
    std::thread::sleep(Duration::from_millis(50));
    desk.tap(C);
    desk.key(LEFT_CTRL, 0);
    assert_eq!(original.keys(4), "+29 +46 -46 -29", "who saw a key go down sees it come up");
    program.has(1);
    desk.tap(A);
    assert_eq!(program.screen.keys(2), "+30 -30");
}

#[test]
#[ignore = "needs /dev/uinput"]
fn letting_go_brings_up_what_is_down() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.take();
    program.has(1);
    desk.key(LEFT_META, 1);
    desk.key(A, 1);
    // A key without a rule.
    desk.key(225, 1);
    assert_eq!(program.screen.keys(3), "+97 +30 +225");
    program.shared.send(Cmd::Take(false));
    program.has(0);
    assert_eq!(program.screen.keys(3), "-30 -97 -225");
    // It also lets go when nobody is there, and one more key would wake the screen.
    program.screen.stays_empty();
}

/// The kernel keeps 64 events for a program that reads a keyboard. What does not fit is lost.
/// Whoever is at the screen now may be somebody else. Nobody has told us yet, and maybe nobody will.
#[test]
#[ignore = "needs /dev/uinput"]
fn no_key_is_ours_while_another_console_is_on_the_screen() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.take();
    program.has(1);
    let recorded = program.record(|| true);
    desk.tap(A);
    assert_eq!(recorded.recv_timeout(Duration::from_secs(2)), Ok((A, false)));
    assert_eq!(recorded.recv_timeout(Duration::from_secs(2)), Ok((A, true)));
    SCREEN.store(2, Ordering::Relaxed);
    let theirs = Screen::of(&desk.path);
    desk.tap(C);
    program.has(0);
    assert!(recorded.recv_timeout(Duration::from_secs(2)).is_err(), "it was typed for somebody else");
    program.screen.stays_empty();
    desk.tap(A);
    assert_eq!(theirs.keys(2), "+30 -30", "they have their keyboard");
    SCREEN.store(1, Ordering::Relaxed);
    program.has(1);
    desk.tap(A);
    assert_eq!(program.screen.keys(2), "+30 -30");
}

/// Ctrl and Alt go down here, and come up where we do not see it. After that F5 is F5, and leads to no text
/// console.
#[test]
#[ignore = "needs /dev/uinput"]
fn what_comes_up_elsewhere_is_not_held() {
    let _alone = alone();
    let (desk, other) = (Desk::new("desk"), Desk::other("other"));
    let program = Program::start("version = 1\n");
    program.take();
    program.has(2);
    let hold = |d: &Desk| {
        [LEFT_CTRL, LEFT_ALT].iter().for_each(|k| d.key(*k, 1));
        program.screen.all();
    };
    let come_up = |d: &Desk| [LEFT_ALT, LEFT_CTRL].iter().for_each(|k| d.key(*k, 0));
    let f5 = || {
        program.screen.all();
        desk.tap(F5);
        program.screen.all()
    };
    let mut typed = Vec::new();

    hold(&desk);
    SCREEN.store(2, Ordering::Relaxed);
    come_up(&desk);
    program.has(0);
    SCREEN.store(1, Ordering::Relaxed);
    program.has(2);
    typed.push(("on another console", f5()));

    hold(&desk);
    let recorded = program.record(|| true);
    program.screen.all();
    come_up(&desk);
    for key in [LEFT_ALT, LEFT_CTRL] {
        assert_eq!(recorded.recv_timeout(Duration::from_secs(2)), Ok((key, true)));
    }
    drop(recorded);
    typed.push(("in a recording", f5()));

    hold(&other);
    program.leave_out(&[OTHER_ID]);
    program.has(1);
    come_up(&other);
    typed.push(("on a keyboard that is left out", f5()));

    program.leave_out(&[]);
    program.has(2);
    hold(&other);
    drop(other);
    program.has(1);
    typed.push(("on a keyboard that is gone", f5()));

    let wrong: Vec<_> = typed.iter().filter(|(_, keys)| keys != "+63 -63").collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// With pauses in it, a macro can go on for longer than its user is at the screen.
#[test]
#[ignore = "needs /dev/uinput"]
fn a_macro_does_not_type_for_the_next_user() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let steps = "\"linux:a\", { wait_ms = 500 }, \"linux:c\"";
    let program = Program::start(&format!("version = 1\n[bind]\nf5 = {{ seq = [{steps}] }}\n"));
    program.take();
    program.has(1);
    desk.tap(63);
    assert_eq!(program.screen.keys(2), "+30 -30");
    SCREEN.store(2, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(text(&program.screen.events()), "");
}

#[test]
#[ignore = "needs /dev/uinput"]
fn a_long_macro_arrives_whole() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let steps = ["\"linux:a\""; 60].join(", ");
    let program = Program::start(&format!("version = 1\n[bind]\nf5 = {{ seq = [{steps}] }}\n"));
    program.take();
    program.has(1);
    desk.tap(63);
    assert_eq!(program.screen.keys(120), ["+30 -30"; 60].join(" "));
}

/// GNOME can believe that a modifier is down long after it came up, and only its own key takes that back.
#[test]
#[ignore = "needs /dev/uinput"]
fn who_asks_for_it_gets_every_modifier_up_in_the_desktop_as_well() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.take();
    program.has(1);
    // The key in between means nothing. Without it, Super alone would open the overview.
    let all = [29, 42, 54, 56, 97, 100, 125, 126].map(|k| format!("+{k} +240 -240 -{k}")).join(" ");
    let (shifts, esc) = ([42, 54], 1);
    shifts.iter().for_each(|k| desk.key(*k, 1));
    desk.tap(esc);
    let typed = program.screen.keys(2 + 2 + 2 + 32);
    assert!(typed.ends_with(&all), "the panic chord: {typed}");
    shifts.iter().for_each(|k| desk.key(*k, 0));
    program.shared.send(Cmd::LetGo);
    assert_eq!(program.screen.keys(32), all, "the menu");
    program.screen.stays_empty();
}

#[test]
#[ignore = "needs /dev/uinput"]
fn keyboards_come_and_go() {
    let _alone = alone();
    let program = Program::start("version = 1\n");
    program.take();
    let first = Desk::new("first");
    program.has(1);
    let second = Desk::new("second");
    assert_eq!(program.has(2), Count { found: 2, taken: 2, busy: false, refused: false });
    // Shift of one keyboard counts for the other.
    first.key(42, 1);
    second.tap(A);
    first.key(42, 0);
    assert_eq!(program.screen.keys(4), "+42 +30 -30 -42");
    second.key(LEFT_META, 1);
    assert_eq!(program.screen.keys(1), "+97");
    drop(second);
    assert_eq!(program.screen.keys(1), "-97", "unplugged with a key down");
    program.has(1);
}

#[test]
#[ignore = "needs /dev/uinput"]
fn a_keyboard_that_another_program_has_is_taken_later() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let other = Screen::of(&desk.path);
    sys::grab(&other.0, true).unwrap();
    let program = Program::start("version = 1\n");
    program.take();
    let count = program.keyboards(|c| c.busy);
    assert_eq!(count, Count { found: 1, taken: 0, busy: true, refused: false });
    sys::grab(&other.0, false).unwrap();
    assert!(!program.has(1).busy);
}

#[test]
#[ignore = "needs /dev/uinput"]
fn the_lights_follow_the_desktop() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.take();
    program.has(1);
    desk.tap(CAPS_LOCK);
    assert_eq!(program.screen.keys(2), "+58 -58");
    sys::write(&program.screen.0, &[Event::new(kind::LED, sys::LED_CAPS_LOCK, 1)]).unwrap();
    wait_for("the light", || program.shared.light(sys::LED_CAPS_LOCK).then_some(()));
    assert!(!program.shared.light(sys::LED_NUM_LOCK));
    sys::write(&program.screen.0, &[Event::new(kind::LED, sys::LED_CAPS_LOCK, 0)]).unwrap();
    wait_for("no light", || (!program.shared.light(sys::LED_CAPS_LOCK)).then_some(()));
}

#[test]
#[ignore = "needs /dev/uinput"]
fn keys_that_are_recorded_reach_nobody_else() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.take();
    program.has(1);
    desk.key(LEFT_META, 1);
    assert_eq!(program.screen.keys(1), "+97");
    let recorded = program.record(|| true);
    assert_eq!(program.screen.keys(1), "-97", "nothing stays down");
    desk.tap(A);
    let key = || recorded.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!([key(), key()], [(A, false), (A, true)]);
    drop(recorded);
    desk.key(LEFT_META, 0);
    desk.tap(A);
    assert_eq!(program.screen.keys(2), "+30 -30");
}

/// The window that records loses its place in front. The next key is for whoever is there now, and not lost.
#[test]
#[ignore = "needs /dev/uinput"]
fn the_first_key_after_a_recording_arrives() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.take();
    program.has(1);
    let in_front = Arc::new(AtomicBool::new(true));
    let goes_on = in_front.clone();
    let recorded = program.record(move || goes_on.load(Ordering::Relaxed));
    let key = || recorded.recv_timeout(Duration::from_secs(2));
    desk.tap(A);
    assert_eq!([key(), key()], [Ok((A, false)), Ok((A, true))]);
    in_front.store(false, Ordering::Relaxed);
    desk.tap(C);
    assert_eq!(program.screen.keys(2), "+46 -46");
    assert!(key().is_err(), "it was typed for somebody else");
}

/// It went down for the recording. However often it repeats after that, its shortcut does not run.
#[test]
#[ignore = "needs /dev/uinput"]
fn a_key_that_is_held_since_a_recording_does_nothing() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n[bind]\nf5 = { seq = [\"linux:a\"] }\n");
    program.take();
    program.has(1);
    let in_front = Arc::new(AtomicBool::new(true));
    let goes_on = in_front.clone();
    let recorded = program.record(move || goes_on.load(Ordering::Relaxed));
    desk.key(F5, 1);
    assert_eq!(recorded.recv_timeout(Duration::from_secs(2)), Ok((F5, false)));
    in_front.store(false, Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(400));
    desk.key(F5, 0);
    assert_eq!(program.screen.all(), "");
    desk.tap(F5);
    assert_eq!(program.screen.keys(2), "+30 -30");
}

#[test]
#[ignore = "needs /dev/uinput"]
fn the_pointer_in_a_keyboard_goes_on() {
    let _alone = alone();
    let more = [(kind::REL, vec![0, 1, 8]), (kind::KEY, vec![0x110, 0x111])];
    let desk = Desk::with("both in one", OURS, &more);
    let program = Program::start("version = 1\n");
    program.take();
    program.has(1);
    let before: Vec<_> = samehands_linux::keyboards::devices();
    sys::write(&desk.fd, &[Event::new(kind::REL, 0, 5), Event::new(kind::REL, 1, -3)]).unwrap();
    let path = wait_for("our pointer", || {
        samehands_linux::keyboards::devices().into_iter().find(|d| !before.contains(d))
    });
    let pointer = Screen::of(&path);
    sys::write(&desk.fd, &[Event::new(kind::REL, 0, 7)]).unwrap();
    sys::write(&desk.fd, &[Event::new(kind::KEY, 0x110, 1)]).unwrap();
    desk.tap(A);
    let mut seen = Vec::new();
    wait_for("the pointer", || {
        seen.extend(pointer.events().iter().map(|e| (e.kind, e.code, e.value)));
        (seen == [(kind::REL, 0, 7), (kind::KEY, 0x110, 1)]).then_some(())
    });
    assert_eq!(program.screen.keys(2), "+30 -30");
    // Its button must not stay down when the keyboard goes back to the desktop.
    program.shared.send(Cmd::Take(false));
    wait_for("the button", || {
        pointer.events().iter().any(|e| (e.kind, e.code, e.value) == (kind::KEY, 0x110, 0)).then_some(())
    });
}

#[test]
#[ignore = "needs /dev/uinput"]
fn calls_come_after_the_keys_before_them() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.take();
    program.has(1);
    // ⌘Q quits the app.
    desk.key(LEFT_META, 1);
    desk.tap(16);
    desk.key(LEFT_META, 0);
    match program.told.recv_timeout(Duration::from_secs(2)).unwrap() {
        Told::Call(c) => assert_eq!(format!("{c:?}"), "App(Quit)"),
        Told::Notice(n) => panic!("{n}"),
    }
}

#[test]
#[ignore = "needs /dev/uinput"]
fn a_held_key_repeats_as_the_desktop_wants() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    let before = sys::repeat(&Screen::of(&desk.path).0).unwrap();
    program.shared.send(Cmd::Repeat([200, 40]));
    program.take();
    program.has(1);
    let now = || sys::repeat(&Screen::of(&desk.path).0).unwrap();
    assert_eq!(now(), [200, 40]);
    program.shared.send(Cmd::Repeat([300, 50]));
    wait_for("the new speed", || (now() == [300, 50]).then_some(()));
    drop(program);
    assert_eq!(now(), before);
}

/// How fast it repeats is set each time that a keyboard is taken or let go, and the kernel makes events of
/// that. The key that comes after them, maybe much later, must not get their time.
#[test]
#[ignore = "needs /dev/uinput"]
fn a_key_has_the_time_at_which_it_was_typed() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let mut keyboard = Keyboard::open(&desk.path, &Rights::put_away().unwrap(), true).unwrap().unwrap();
    for _ in 0..6 {
        assert!(keyboard.take().unwrap());
        keyboard.set_repeat([200, 40]);
        keyboard.let_go();
    }
    assert!(keyboard.take().unwrap());
    std::thread::sleep(Duration::from_millis(50));
    let before = sys::now_us();
    desk.key(A, 1);
    let mut events = Vec::new();
    keyboard.read(&mut events).unwrap();
    let key = events.iter().find(|e| e.kind == kind::KEY).unwrap();
    assert!(key.t_us >= before, "{} µs too old", before - key.t_us);
}

/// The kernel needs some time for each. What is typed meanwhile on one that is still ours reaches nobody.
#[test]
#[ignore = "needs /dev/uinput"]
fn all_keyboards_are_let_go_at_once() {
    let _alone = alone();
    let desks: Vec<Desk> = (0..8).map(|i| Desk::other(&format!("desk {i}"))).collect();
    let originals: Vec<Screen> = desks.iter().map(|d| Screen::of(&d.path)).collect();
    sys::grab(&originals[0].0, true).unwrap();
    let start = Instant::now();
    sys::grab(&originals[0].0, false).unwrap();
    let one = start.elapsed();
    let program = Program::start("version = 1\n");
    let ways: [&dyn Fn(&Program); 2] = [&|p| p.shared.send(Cmd::Take(false)), &|p| p.leave_out(&[OTHER_ID])];
    for let_go in ways {
        program.take();
        program.has(8);
        let_go(&program);
        let mut free = [None; 8];
        let mut free: Vec<Instant> = wait_for("keys that arrive", || {
            for (i, free) in free.iter_mut().enumerate().filter(|(_, free)| free.is_none()) {
                desks[i].tap(A);
                *free = (!originals[i].events().is_empty()).then(Instant::now);
            }
            free.into_iter().collect()
        });
        free.sort();
        let between = free[7] - free[0];
        eprintln!("one takes {one:?}; between the first and the last of eight: {between:?}");
        assert!(between < one + Duration::from_millis(20));
    }
}

#[test]
#[ignore = "needs /dev/uinput"]
fn the_panic_chord_stops_and_starts_it() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.take();
    program.has(1);
    program.shared.send(Cmd::Control(Control::TogglePause));
    let mode = loop {
        if let News::Mode(m) = program.news.recv_timeout(Duration::from_secs(2)).unwrap() {
            break m;
        }
    };
    assert_ne!(mode, samehands_core::RunMode::Active);
    desk.tap(A);
    assert_eq!(program.screen.keys(2), "+30 -30");
}

/// More events than the kernel keeps for a reader.
fn flood(desk: &Desk) {
    (0..400).for_each(|_| desk.tap(A));
}

fn keys(keyboard: &mut Keyboard) -> String {
    let mut events = Vec::new();
    keyboard.read(&mut events).unwrap();
    text(&events.into_iter().filter(|e| e.kind == kind::KEY).collect::<Vec<_>>())
}

#[test]
#[ignore = "needs /dev/uinput"]
fn after_lost_events_the_keys_are_what_they_are() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let mut keyboard = Keyboard::open(&desk.path, &Rights::put_away().unwrap(), true).unwrap().unwrap();
    assert!(keyboard.take().unwrap());
    desk.key(LEFT_META, 1);
    assert_eq!(keys(&mut keyboard), "+125");
    desk.key(C, 1);
    flood(&desk);
    desk.key(LEFT_META, 0);
    desk.key(LEFT_ALT, 1);
    // What the kernel still has is told as it was, and before it what is missing in between.
    let told = keys(&mut keyboard);
    assert!(told.ends_with(" -125 +56"), "{told}");
    let mut down = Vec::from([LEFT_META.to_string()]);
    for key in told.split(' ') {
        match key.split_at(1) {
            ("+", code) => down.push(code.into()),
            (_, code) => drop(down.remove(down.iter().position(|d| d == code).expect(&told))),
        }
    }
    assert_eq!(down, ["46", "56"], "{told}");
    desk.key(C, 0);
    assert_eq!(keys(&mut keyboard), "-46");
}

#[test]
#[ignore = "needs /dev/uinput"]
fn what_happened_before_does_not_count() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let mut keyboard = Keyboard::open(&desk.path, &Rights::put_away().unwrap(), true).unwrap().unwrap();
    flood(&desk);
    assert!(keyboard.take().unwrap());
    desk.key(LEFT_META, 1);
    desk.key(C, 1);
    assert_eq!(keys(&mut keyboard), "+125 +46");
}

/// Not a test of speed, but of a mistake that makes typing slow.
#[test]
#[ignore = "needs /dev/uinput"]
fn a_key_takes_no_time() {
    let _alone = alone();
    let desk = Desk::new("desk");
    let program = Program::start("version = 1\n");
    program.take();
    program.has(1);
    let mut times = Vec::new();
    for _ in 0..200 {
        let start = Instant::now();
        desk.key(A, 1);
        while program.screen.events().is_empty() {
            std::hint::spin_loop();
        }
        times.push(start.elapsed());
        desk.key(A, 0);
        while program.screen.events().is_empty() {
            std::hint::spin_loop();
        }
    }
    times.sort();
    eprintln!("half of the keys: under {:?}, 99 of 100: under {:?}", times[100], times[198]);
    assert!(times[100] < Duration::from_millis(5), "{:?}", times[100]);
}

#[test]
#[ignore = "needs /dev/uinput"]
fn an_answer_shows_that_the_thread_lives() {
    let _alone = alone();
    let program = Program::start("version = 1\n");
    program.shared.send(Cmd::Ping(12345));
    wait_for("the answer", || (program.shared.pong.load(Ordering::Acquire) == 12345).then_some(()));
}

/// As if we were not there.
#[test]
#[ignore = "needs /dev/uinput"]
fn a_keyboard_that_is_left_out_is_not_ours() {
    let _alone = alone();
    let (desk, other) = (Desk::new("desk"), Desk::other("other"));
    let program = Program::start("version = 1\n");
    program.leave_out(&[OTHER_ID]);
    program.take();
    assert_eq!(program.has(1), Count { found: 1, taken: 1, busy: false, refused: false });
    let original = Screen::of(&other.path);
    for keyboard in [&other, &desk] {
        keyboard.key(LEFT_META, 1);
        keyboard.tap(C);
        keyboard.key(LEFT_META, 0);
    }
    assert_eq!(original.keys(4), "+125 +46 -46 -125", "the desktop has its keys");
    assert_eq!(program.screen.keys(4), "+97 +46 -46 -97", "and we have those of the other one");
    program.screen.stays_empty();
}

/// The settings can change while somebody types.
#[test]
#[ignore = "needs /dev/uinput"]
fn a_keyboard_can_be_left_out_and_come_back_at_any_time() {
    let _alone = alone();
    let (desk, other) = (Desk::new("desk"), Desk::other("other"));
    let before = sys::repeat(&Screen::of(&other.path).0).unwrap();
    let program = Program::start("version = 1\n");
    program.shared.send(Cmd::Repeat([200, 40]));
    program.take();
    program.has(2);
    other.key(LEFT_META, 1);
    other.key(A, 1);
    assert_eq!(program.screen.keys(2), "+97 +30");
    program.leave_out(&[OTHER_ID]);
    assert_eq!(program.screen.keys(2), "-30 -97", "nothing stays down");
    program.has(1);
    let original = Screen::of(&other.path);
    assert_eq!(sys::repeat(&original.0).unwrap(), before);
    other.key(A, 0);
    other.key(LEFT_META, 0);
    other.tap(C);
    assert_eq!(original.keys(4), "-30 -125 +46 -46");
    program.screen.stays_empty();
    desk.tap(A);
    assert_eq!(program.screen.keys(2), "+30 -30", "the other one goes on");

    other.key(LEFT_CTRL, 1);
    program.leave_out(&[]);
    std::thread::sleep(Duration::from_millis(50));
    other.tap(C);
    other.key(LEFT_CTRL, 0);
    assert_eq!(original.keys(4), "+29 +46 -46 -29", "who saw a key go down sees it come up");
    program.has(2);
    other.tap(A);
    assert_eq!(program.screen.keys(2), "+30 -30");
}

#[test]
#[ignore = "needs /dev/uinput"]
fn a_keyboard_that_is_left_out_can_be_plugged_in_later() {
    let _alone = alone();
    let program = Program::start("version = 1\n");
    program.leave_out(&[OTHER_ID]);
    program.take();
    let other = Desk::other("other");
    program.plugged(&[("other", OTHER_ID, false)]);
    sys::grab(&Screen::of(&other.path).0, true).expect("nobody has it");
    drop(other);
    program.plugged(&[]);
}

/// A new device belongs to root for a moment, and is refused until the system has given us the right to it.
#[test]
#[ignore = "needs /dev/uinput"]
fn a_keyboard_that_was_refused_at_first_is_no_missing_right() {
    let _alone = alone();
    // Root may open everything. Not this thread any more, nor those that it starts.
    let mut root = capabilities(None).unwrap();
    root.effective.remove(CapabilitySet::DAC_OVERRIDE | CapabilitySet::DAC_READ_SEARCH);
    set_capabilities(None, root).unwrap();
    let other = Desk::other("other");
    let mode = || std::fs::metadata(&other.path).unwrap().permissions().mode() & 0o777;
    let set = |mode| std::fs::set_permissions(&other.path, PermissionsExt::from_mode(mode)).unwrap();
    // The system sets the rights of a new device as well, a little later.
    wait_for("a closed device", || {
        set(0);
        std::thread::sleep(Duration::from_millis(100));
        (mode() == 0).then_some(())
    });
    let program = Program::start("version = 1\n");
    program.leave_out(&[OTHER_ID]);
    program.keyboards(|c| c.refused);
    set(0o660);
    assert_eq!(program.keyboards(|c| !c.refused), Count::default());
}

/// A mouse can have a keyboard in it that nobody knows of.
#[test]
#[ignore = "needs /dev/uinput"]
fn it_tells_on_which_keyboards_letters_were_typed() {
    let _alone = alone();
    let (desk, other) = (Desk::new("desk"), Desk::other("other"));
    let program = Program::start("version = 1\n");
    program.plugged(&[("desk", "0001:0002", false), ("other", OTHER_ID, false)]);
    // Nobody has to take them for that.
    desk.tap(A);
    program.plugged(&[("desk", "0001:0002", true), ("other", OTHER_ID, false)]);
    program.take();
    program.has(2);
    other.tap(LEFT_CTRL);
    other.tap(63);
    desk.tap(C);
    assert_eq!(program.screen.keys(6).split(' ').count(), 6);
    let more = program.news.try_iter().any(|n| matches!(n, News::Plugged(_)));
    assert!(!more, "F5 is no letter, and the first one is enough");
    other.tap(C);
    program.plugged(&[("desk", "0001:0002", true), ("other", OTHER_ID, true)]);
}
