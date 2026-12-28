//! Everything that calls macOS: the tap that sees every key first, the loop of the main thread, the
//! permission, and the app in front. The rest of the crate is safe code.
//!
//! All of it belongs to the main thread, and the Mac calls back on the main thread only.

use crate::event::{self, Kind, Raw};
use crate::translate::Out;
use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSEvent, NSEventMask, NSEventType, NSRunningApplication, NSWorkspace,
    NSWorkspaceApplicationKey, NSWorkspaceDidActivateApplicationNotification,
};
use objc2_core_foundation::{
    CFAbsoluteTimeGetCurrent, CFBoolean, CFDictionary, CFMachPort, CFRetained, CFRunLoop, CFRunLoopSource,
    CFRunLoopTimer, CFRunLoopTimerContext, CFString, kCFRunLoopCommonModes, kCFRunLoopDefaultMode,
};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
    CGEventTapProxy, CGEventType,
};
use objc2_foundation::NSNotification;
use samehands_core::Key;
use std::cell::RefCell;
use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

/// What a program does with what the Mac tells. One call at a time, all on the main thread.
pub trait Ears: Sized + 'static {
    /// Whether an event counts as a key of a keyboard. `mark`: what its maker wrote on it. `sender`: the
    /// program that made it, or 0 for a real keyboard.
    fn is_key(&self, mark: i64, sender: i64) -> bool;
    /// A key of a keyboard, and what goes out instead of it.
    fn key(&mut self, raw: &Raw) -> Vec<Out>;
    /// What the mouse did, by its flags, and the flags that go out.
    fn mouse(&mut self, flags: u64) -> u64;
    /// The Mac did not want to wait, and turned the tap off.
    fn tap_is_off(&mut self);
    /// Some time has passed. `me`: where the Mac finds this, for a new tap.
    fn tick(&mut self, me: &'static RefCell<Self>);
}

/// Events that we made: they are nobody's keys.
pub const OURS: i64 = 0x5348_0001;
/// Events that stand for keys of a keyboard, in the self-test.
pub const PRETEND: i64 = 0x5348_0002;

/// Between two calls of [`Ears::tick`].
const TICK: f64 = 0.5;

/// Every key down and up, every modifier, and what the buttons and the wheel of a mouse do.
const KEYS: u64 = 1 << 10 | 1 << 11 | 1 << 12;
const MOUSE: u64 = 0b1101_1110 | 1 << 22 | 0b111 << 25;

/// The kind of the keyboard that was used last. What a key types depends on it.
static KEYBOARD: AtomicI64 = AtomicI64::new(0);
static END: AtomicBool = AtomicBool::new(false);

thread_local! {
    static TIMER: RefCell<Option<CFRetained<CFRunLoopTimer>>> = const { RefCell::new(None) };
}

/// The place in the way of every key where a program can change it. Dropping it gives the keys back.
pub struct Tap {
    port: CFRetained<CFMachPort>,
    source: CFRetained<CFRunLoopSource>,
}

impl Tap {
    /// The first one that sees the keys of this session. `None`: the Mac does not allow it.
    pub fn new<E: Ears>(ears: &'static RefCell<E>) -> Option<Tap> {
        // SAFETY: `ears` lives as long as the program, and `on_event` takes it for what it is.
        let port = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::Default,
                KEYS | MOUSE,
                Some(on_event::<E>),
                std::ptr::from_ref(ears).cast_mut().cast(),
            )
        }?;
        Tap::start(port)
    }

    /// The last one, which keeps what the first one lets through, if it comes from this program.
    pub fn behind(seen: &'static RefCell<Vec<Out>>) -> Option<Tap> {
        // SAFETY: `seen` lives as long as the program, and `on_result` takes it for what it is.
        let port = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::TailAppendEventTap,
                CGEventTapOptions::Default,
                KEYS,
                Some(on_result),
                std::ptr::from_ref(seen).cast_mut().cast(),
            )
        }?;
        Tap::start(port)
    }

    fn start(port: CFRetained<CFMachPort>) -> Option<Tap> {
        let source = CFMachPort::new_run_loop_source(None, Some(&port), 0)?;
        // SAFETY: it is a constant of the system.
        CFRunLoop::main()?.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        let tap = Tap { port, source };
        tap.turn_on();
        Some(tap)
    }

    pub fn turn_on(&self) {
        CGEvent::tap_enable(&self.port, true);
    }

    pub fn is_on(&self) -> bool {
        CGEvent::tap_is_enabled(&self.port)
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        CGEvent::tap_enable(&self.port, false);
        self.source.invalidate();
        self.port.invalidate();
    }
}

/// Our code must not end in the middle of the Mac's. Without us the keys are what they were.
fn guard<T>(work: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| std::process::abort())
}

unsafe extern "C-unwind" fn on_event<E: Ears>(
    proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    info: *mut c_void,
) -> *mut CGEvent {
    let same = event.as_ptr();
    // SAFETY: `info` is the `&'static RefCell<E>` of `Tap::new`.
    let ears = unsafe { &*info.cast::<RefCell<E>>() };
    guard(|| {
        let Ok(mut ears) = ears.try_borrow_mut() else { return same };
        if matches!(kind, CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput) {
            ears.tap_is_off();
            return same;
        }
        // SAFETY: the event is there during the call. Only the two kinds above may come without one.
        let event = unsafe { event.as_ref() };
        let flags = CGEvent::flags(Some(event)).bits();
        let kind = match kind {
            CGEventType::KeyDown => Kind::Down,
            CGEventType::KeyUp => Kind::Up,
            CGEventType::FlagsChanged => Kind::Flags,
            _ => {
                let ours = ears.mouse(flags);
                if ours != flags {
                    CGEvent::set_flags(Some(event), CGEventFlags::from_bits_retain(ours));
                }
                return same;
            }
        };
        let mark = number(event, CGEventField::EventSourceUserData);
        if !ears.is_key(mark, number(event, CGEventField::EventSourceUnixProcessID)) {
            return same;
        }
        KEYBOARD.store(number(event, CGEventField::KeyboardEventKeyboardType), Ordering::Relaxed);
        let code = number(event, CGEventField::KeyboardEventKeycode) as u16;
        let out = ears.key(&Raw { code, kind, flags, t_ms: now_ms() });
        drop(ears);
        // What is posted here comes before the event itself.
        let (itself, before) = match out.split_last() {
            Some((Out::Same, before)) => (same, before),
            _ => (null_mut(), &out[..]),
        };
        // SAFETY: the proxy is the one of this call.
        let post = |e: &CGEvent| unsafe { CGEvent::tap_post_event(proxy, Some(e)) };
        for o in before {
            match o {
                Out::Same => post(event),
                o => events(o, OURS).iter().for_each(|e| post(e)),
            }
        }
        itself
    })
}

unsafe extern "C-unwind" fn on_result(
    _: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    info: *mut c_void,
) -> *mut CGEvent {
    let same = event.as_ptr();
    // SAFETY: `info` is the `&'static RefCell` of `Tap::behind`, and the event is there during the call.
    let (seen, event) = unsafe { (&*info.cast::<RefCell<Vec<Out>>>(), event.as_ref()) };
    guard(|| {
        if ![OURS, PRETEND].contains(&number(event, CGEventField::EventSourceUserData)) {
            return same;
        }
        let code = number(event, CGEventField::KeyboardEventKeycode) as u16;
        let flags = CGEvent::flags(Some(event)).bits();
        let down = match kind {
            CGEventType::FlagsChanged => Key::from_kvk(code)
                .and_then(event::of_modifier)
                .is_some_and(|f| flags & f & event::SIDES != 0),
            kind => kind == CGEventType::KeyDown,
        };
        let repeats = number(event, CGEventField::KeyboardEventAutorepeat) != 0;
        seen.borrow_mut().push(Out::Key { code, down, flags, repeats });
        null_mut()
    })
}

fn number(event: &CGEvent, field: CGEventField) -> i64 {
    CGEvent::integer_value_field(Some(event), field)
}

/// The events of one thing that goes out.
fn events(out: &Out, mark: i64) -> Vec<CFRetained<CGEvent>> {
    let new = |code: u16, down: bool, flags: u64| {
        let e = CGEvent::new_keyboard_event(None, code, down)?;
        CGEvent::set_flags(Some(&e), CGEventFlags::from_bits_retain(flags));
        CGEvent::set_integer_value_field(Some(&e), CGEventField::EventSourceUserData, mark);
        let keyboard = KEYBOARD.load(Ordering::Relaxed);
        if keyboard != 0 {
            CGEvent::set_integer_value_field(Some(&e), CGEventField::KeyboardEventKeyboardType, keyboard);
        }
        Some(e)
    };
    match out {
        Out::Key { code, down, flags, repeats } => {
            let e = new(*code, *down, *flags);
            if let Some(e) = &e {
                if matches!(Key::from_kvk(*code), Some(k) if k == Key::CapsLock || event::of_modifier(k).is_some())
                {
                    CGEvent::set_type(Some(e), CGEventType::FlagsChanged);
                }
                CGEvent::set_integer_value_field(
                    Some(e),
                    CGEventField::KeyboardEventAutorepeat,
                    i64::from(*repeats),
                );
            }
            e.into_iter().collect()
        }
        Out::Text(text) => {
            let units: Vec<u16> = text.encode_utf16().collect();
            let typed = [true, false].into_iter().filter_map(|down| new(0, down, event::ALWAYS));
            typed
                .inspect(|e| {
                    // SAFETY: the text is there during the call, and as long as it says.
                    unsafe { CGEvent::keyboard_set_unicode_string(Some(e), units.len() as _, units.as_ptr()) }
                })
                .collect()
        }
        Out::Same | Out::Wait(_) | Out::Call(_) | Out::Notice(_) => Vec::new(),
    }
}

/// Send keys without an event of the keyboard.
pub fn post(out: &[Out]) {
    for e in out.iter().flat_map(|o| events(o, OURS)) {
        CGEvent::post(CGEventTapLocation::SessionEventTap, Some(&e));
    }
}

/// Press a key of the pretended keyboard, where those of real ones come in.
pub fn pretend(raw: &Raw) {
    for e in events(&raw.itself(), PRETEND) {
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&e));
    }
}

/// Milliseconds since some moment before the first call.
pub fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1000
}

/// Listen until the program ends.
pub fn run<E: Ears>(ears: &'static RefCell<E>) {
    let mut context = CFRunLoopTimerContext {
        version: 0,
        info: std::ptr::from_ref(ears).cast_mut().cast(),
        retain: None,
        release: None,
        copyDescription: None,
    };
    let now = CFAbsoluteTimeGetCurrent();
    // SAFETY: `ears` lives as long as the program, and `on_timer` takes it for what it is.
    let timer = unsafe { CFRunLoopTimer::new(None, now, TICK, 0, 0, Some(on_timer::<E>), &mut context) };
    if let Some(main) = CFRunLoop::main() {
        // SAFETY: it is a constant of the system.
        main.add_timer(timer.as_deref(), unsafe { kCFRunLoopCommonModes });
    }
    TIMER.set(timer);
    CFRunLoop::run();
}

/// Listen no longer.
pub fn stop() {
    if let Some(main) = CFRunLoop::main() {
        main.stop();
    }
}

/// Listen for a while.
pub fn run_for(seconds: f64) {
    // SAFETY: it is a constant of the system.
    CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, seconds, false);
}

unsafe extern "C-unwind" fn on_timer<E: Ears>(_: *mut CFRunLoopTimer, info: *mut c_void) {
    // SAFETY: `info` is the `&'static RefCell<E>` of `run`.
    let ears: &'static RefCell<E> = unsafe { &*info.cast::<RefCell<E>>() };
    guard(|| {
        if let Ok(mut now) = ears.try_borrow_mut() {
            now.tick(ears);
        }
    });
}

/// Call [`Ears::tick`] sooner than it would be.
pub fn again_in(ms: u64) {
    TIMER.with_borrow(|t| {
        if let Some(t) = t {
            t.set_next_fire_date(CFAbsoluteTimeGetCurrent() + (ms as f64 / 1000.0).min(TICK));
        }
    });
}

/// From now on, the user and the Mac can only ask this program to end.
pub fn end_on_request() {
    extern "C" fn on_signal(_: libc::c_int) {
        END.store(true, Ordering::Relaxed);
    }
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: storing a number is all that the handler does.
        unsafe { libc::signal(signal, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t) };
    }
}

pub fn shall_end() -> bool {
    END.load(Ordering::Relaxed)
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXIsProcessTrustedWithOptions(options: Option<&CFDictionary>) -> u8;
}

/// Whether the user allows this program to change keys (Privacy & Security > Accessibility). `ask`: the Mac
/// may ask the user for it.
pub fn is_allowed(ask: bool) -> bool {
    // SAFETY: the option is a constant of the system, and the function only reads what it gets.
    unsafe {
        let options = CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[CFBoolean::new(ask)]);
        AXIsProcessTrustedWithOptions(Some(options.as_opaque())) != 0
    }
}

/// A program with windows.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct App {
    /// Its bundle, by which the settings know it: "com.apple.Terminal".
    pub id: String,
    pub name: String,
    pub pid: i32,
}

impl From<&NSRunningApplication> for App {
    fn from(a: &NSRunningApplication) -> App {
        let text =
            |s: Option<Retained<objc2_foundation::NSString>>| s.map(|s| s.to_string()).unwrap_or_default();
        App { id: text(a.bundleIdentifier()), name: text(a.localizedName()), pid: a.processIdentifier() }
    }
}

/// The app that gets the keys.
pub fn front() -> App {
    NSWorkspace::sharedWorkspace().frontmostApplication().map(|a| App::from(&*a)).unwrap_or_default()
}

/// The apps that are in the Dock.
pub fn apps() -> Vec<App> {
    let all = NSWorkspace::sharedWorkspace().runningApplications();
    let in_the_dock = all.iter().filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular);
    in_the_dock.map(|a| App::from(&*a)).collect()
}

/// Hears of every other app that comes to the front, until it is dropped.
pub struct Watch(Retained<ProtocolObject<dyn NSObjectProtocol>>);

pub fn watch_front(tell: impl Fn(App) + 'static) -> Watch {
    let block = RcBlock::new(move |n: NonNull<NSNotification>| {
        // SAFETY: the notification is there during the call.
        let info = unsafe { n.as_ref() }.userInfo();
        guard(|| {
            // SAFETY: it is a constant of the system.
            let app = info.and_then(|i| i.objectForKey(unsafe { NSWorkspaceApplicationKey }));
            if let Some(app) = app.as_deref().and_then(|a| a.downcast_ref::<NSRunningApplication>()) {
                tell(App::from(app));
            }
        });
    });
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    // SAFETY: without a queue the block runs where the notification is made: on the main thread.
    Watch(unsafe {
        let name = NSWorkspaceDidActivateApplicationNotification;
        center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
    })
}

impl Drop for Watch {
    fn drop(&mut self) {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        // SAFETY: it is what the center gave us.
        unsafe { center.removeObserver(self.0.as_ref()) };
    }
}

/// Sees every key that the windows of this program get, before they do. It needs no permission.
pub struct Monitor(Retained<AnyObject>);

impl Monitor {
    /// `take` says whether the key ends here.
    pub fn new(take: impl Fn(&Raw) -> bool + 'static) -> Option<Monitor> {
        let block = RcBlock::new(move |e: NonNull<NSEvent>| {
            // SAFETY: the event is there during the call.
            let event = unsafe { e.as_ref() };
            let kind = match event.r#type() {
                NSEventType::KeyDown => Kind::Down,
                NSEventType::KeyUp => Kind::Up,
                _ => Kind::Flags,
            };
            let flags = event.modifierFlags().0 as u64;
            let raw = Raw { code: event.keyCode(), kind, flags, t_ms: now_ms() };
            if guard(|| take(&raw)) { null_mut() } else { e.as_ptr() }
        });
        let keys = NSEventMask::KeyDown | NSEventMask::KeyUp | NSEventMask::FlagsChanged;
        // SAFETY: the block gives back the event that it got, or nothing.
        unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(keys, &block) }.map(Monitor)
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        // SAFETY: it is what AppKit gave us.
        unsafe { NSEvent::removeMonitor(&self.0) };
    }
}
