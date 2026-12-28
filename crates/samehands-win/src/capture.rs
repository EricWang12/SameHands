//! Recording a shortcut: while the user presses the keys they want, a keyboard hook takes them, so
//! that ⌘Space or the Windows key does not fire. It lives only as long as one recording. The keys
//! go to the caller and nowhere else: nothing here logs or stores them.

use crate::util::{create_named_event, named_event_exists, user_name};
use samehands_core::config::{BelowHookFacts, KeyboardProfile};
use samehands_core::normalize::{KbdRaw, Normalized, normalize};
use samehands_host::record::{IDLE, LINGER};
pub use samehands_host::record::{Recorded, Recorder};
use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RIDEV_REMOVE, RegisterRawInputDevices};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, KillTimer, MSG, PostThreadMessageW,
    SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_QUIT, WM_TIMER,
};

/// The newest hook goes first, and other keyboard tools may hook again at any time. (Same Hands' own
/// engine waits: see `in_progress`.)
const REHOOK_MS: u32 = 200;

fn flag_name() -> String {
    format!("Local\\samehands-recording-{}", user_name())
}

/// Is a shortcut being recorded, in this program or another one of this user?
pub fn in_progress() -> bool {
    named_event_exists(&flag_name())
}

struct HookState {
    recorder: Recorder,
    /// The keyboard map Windows has loaded now: which physical key a scan code comes from.
    live: BelowHookFacts,
    out: Sender<Recorded>,
    wake: Box<dyn Fn()>,
    last: Instant,
}

impl HookState {
    /// Returns whether to take the key away from Windows.
    fn on_event(&mut self, raw: &KbdRaw) -> bool {
        let input = match normalize(raw, 0, &self.live) {
            Normalized::Event(i) | Normalized::Foreign(i) | Normalized::Impossible { input: i, .. } => i,
            // What the engine itself presses, and artefacts of the keyboard driver.
            _ => return false,
        };
        self.last = Instant::now();
        if input.up && !self.recorder.holds(input.key) {
            return false; // pressed before the recording began
        }
        if let Some(r) = self.recorder.event(input.key, input.up) {
            let _ = self.out.send(r);
            (self.wake)();
        }
        true
    }
}

thread_local! {
    static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam != 0 {
        // SAFETY: for HC_ACTION, lparam points to a KBDLLHOOKSTRUCT valid for this call.
        let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let raw = KbdRaw {
            vk: kb.vkCode,
            scan: kb.scanCode,
            flags: kb.flags,
            extra: kb.dwExtraInfo as u64,
            t_ms: 0,
        };
        let taken = std::panic::catch_unwind(|| {
            STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(|s| s.on_event(&raw))))
        });
        if matches!(taken, Ok(Some(true))) {
            return 1;
        }
    }
    // SAFETY: forwarding the unmodified hook arguments.
    unsafe { CallNextHookEx(std::ptr::null_mut() as HHOOK, code, wparam, lparam) }
}

/// Stop raw keyboard input for this process. While a process has asked for it (the window toolkit
/// does), Windows skips the process's keyboard hook as long as its own window is in front, which is
/// always the case while recording.
fn give_up_raw_keys() {
    let keyboard = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 6,
        dwFlags: RIDEV_REMOVE,
        hwndTarget: std::ptr::null_mut(),
    };
    // SAFETY: one entry of the right size; fails harmlessly when nothing was registered.
    unsafe { RegisterRawInputDevices(&keyboard, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32) };
}

fn hook() -> HHOOK {
    // SAFETY: a low-level keyboard hook with our callback, on a thread that pumps messages.
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), GetModuleHandleW(std::ptr::null()), 0) }
}

/// One recording. Dropping it gives the keyboard back.
pub struct Capture {
    events: Receiver<Recorded>,
    thread: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Capture {
    /// `keyboard`: the roles of the keys in the user's settings. `live`: the map Windows has loaded.
    /// `wake` runs on the recorder's thread after every event.
    pub fn start(
        keyboard: KeyboardProfile,
        live: BelowHookFacts,
        wake: impl Fn() + Send + 'static,
    ) -> Result<Capture, String> {
        give_up_raw_keys();
        let (out, events) = channel();
        let (ready, started) = channel();
        let join = std::thread::Builder::new()
            .name("ku-record".into())
            .spawn(move || {
                let state = HookState {
                    recorder: Recorder::new(keyboard),
                    live,
                    out,
                    wake: Box::new(wake),
                    last: Instant::now(),
                };
                STATE.with(|s| *s.borrow_mut() = Some(state));
                // Seen by the engine for exactly as long as the hook below may take keys.
                let _flag = create_named_event(&flag_name());
                let h = hook();
                // SAFETY: no preconditions.
                let _ = ready.send(if h.is_null() { None } else { Some(unsafe { GetCurrentThreadId() }) });
                if !h.is_null() {
                    pump(h);
                }
            })
            .map_err(|e| e.to_string())?;
        match started.recv() {
            Ok(Some(thread)) => Ok(Capture { events, thread, join: Some(join) }),
            _ => Err("Windows did not let Same Hands listen to the keyboard".into()),
        }
    }

    /// The next event, if there is one.
    pub fn poll(&self) -> Option<Recorded> {
        self.events.try_recv().ok()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        // SAFETY: ends the message loop of our own thread; harmless if it has ended already.
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// Take keys until the chord is complete and released, the time is up, or `Capture` is dropped.
fn pump(mut h: HHOOK) {
    // SAFETY: a thread timer of this thread.
    let timer = unsafe { SetTimer(std::ptr::null_mut(), 0, REHOOK_MS, None) };
    // SAFETY: MSG is plain data.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: valid buffer; all messages of this thread. Hook calls arrive inside this call.
        let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if r == 0 || r == -1 {
            break;
        }
        if msg.message != WM_TIMER {
            continue;
        }
        let (stop, idle) = STATE.with(|s| {
            let mut s = s.borrow_mut();
            let Some(s) = s.as_mut() else { return (true, false) };
            let quiet = s.last.elapsed();
            if !s.recorder.is_done() && quiet > IDLE {
                let _ = s.out.send(s.recorder.give_up());
                (s.wake)();
            }
            let over = s.recorder.is_done() && quiet > LINGER;
            (s.recorder.finished() || over, s.recorder.holds_nothing())
        });
        if stop {
            break;
        }
        if idle {
            let newer = hook();
            if !newer.is_null() {
                // SAFETY: our own hook, replaced by the newer one.
                unsafe { UnhookWindowsHookEx(h) };
                h = newer;
            }
        }
    }
    // SAFETY: our own hook and timer, each released once.
    unsafe {
        UnhookWindowsHookEx(h);
        KillTimer(std::ptr::null_mut(), timer);
    }
    STATE.with(|s| *s.borrow_mut() = None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_config::shortcuts::library;
    use samehands_core::Os;
    use samehands_core::{Key, TriggerKey};
    use std::time::Duration;
    use windows_sys::Win32::UI::Input::GetRegisteredRawInputDevices;

    fn ask_for_raw_keys(flags: u32) {
        // SAFETY: one device entry of this process, no window.
        unsafe {
            let d = RAWINPUTDEVICE {
                usUsagePage: 1,
                usUsage: 6,
                dwFlags: flags,
                hwndTarget: std::ptr::null_mut(),
            };
            assert_ne!(RegisterRawInputDevices(&d, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32), 0);
        }
    }

    fn raw_keys_asked_for() -> bool {
        // SAFETY: a buffer for more entries than this process can have (one per kind of device).
        unsafe {
            let mut d: [RAWINPUTDEVICE; 16] = std::mem::zeroed();
            let mut n = d.len() as u32;
            let size = std::mem::size_of::<RAWINPUTDEVICE>() as u32;
            let got = GetRegisteredRawInputDevices(d.as_mut_ptr(), &mut n, size);
            d.iter().take(got.min(16) as usize).any(|d| (d.usUsagePage, d.usUsage) == (1, 6))
        }
    }

    /// The window toolkit asks for raw keyboard input, and then Windows skips this process's hook
    /// while its own window is in front: nothing would ever be recorded.
    #[test]
    fn raw_keyboard_input_is_given_up_before_recording() {
        ask_for_raw_keys(0);
        assert!(raw_keys_asked_for());
        give_up_raw_keys();
        assert!(!raw_keys_asked_for());
        give_up_raw_keys(); // nothing to give up: fine
    }

    /// Presses F24 (a key no keyboard has and no program here uses) through the real hook.
    /// `cargo test -p samehands-win -- --ignored real_hook`
    #[test]
    #[ignore = "hooks the real keyboard for a moment"]
    fn real_hook_records_and_lets_go() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, INPUT, INPUT_KEYBOARD, KEYEVENTF_KEYUP, SendInput,
        };
        let send = |up: bool| {
            // SAFETY: plain data; one keyboard input with the matching size.
            unsafe {
                let mut i: INPUT = std::mem::zeroed();
                i.r#type = INPUT_KEYBOARD;
                i.Anonymous.ki.wVk = 0x87;
                i.Anonymous.ki.wScan = 0x76;
                i.Anonymous.ki.dwFlags = if up { KEYEVENTF_KEYUP } else { 0 };
                assert_eq!(SendInput(1, &i, std::mem::size_of::<INPUT>() as i32), 1);
            }
        };
        let c = Capture::start(library("", Os::Windows).keyboard, BelowHookFacts::identity(), || {}).unwrap();
        assert!(in_progress());
        std::thread::sleep(Duration::from_millis(450)); // past two re-hooks
        send(false);
        send(true);
        std::thread::sleep(Duration::from_millis(100));
        assert!(matches!(c.poll(), Some(Recorded::Chord(t)) if t.key == TriggerKey::Key(Key::F24)));
        // SAFETY: no preconditions.
        assert_eq!(unsafe { GetAsyncKeyState(0x87) }, 0, "Windows never saw the key");
        let t = Instant::now();
        drop(c);
        assert!(t.elapsed() < Duration::from_millis(500));
        assert!(!in_progress());
    }
}
