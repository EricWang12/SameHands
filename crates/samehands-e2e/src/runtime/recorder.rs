//! The recorder: a low-level keyboard hook, installed on its own thread BEFORE the daemon starts.
//! Because low-level hooks run newest-first, the daemon's hook (installed later) runs first, so the
//! recorder sees exactly the OS-visible stream — what Same Hands let through plus what Same Hands
//! injected (design: `crates/samehands-testkit` notation).

use crate::render::Recorded;
use std::sync::mpsc::channel;
use std::sync::{Mutex, OnceLock};
use std::thread::JoinHandle;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, MSG, PM_NOREMOVE, PeekMessageW,
    PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP,
    WM_USER,
};

const WM_STOP: u32 = WM_APP + 0x30;

struct RecorderState {
    recording: bool,
    events: Vec<Recorded>,
}

fn state() -> &'static Mutex<RecorderState> {
    static S: OnceLock<Mutex<RecorderState>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(RecorderState { recording: false, events: Vec::new() }))
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam != 0 {
        // SAFETY: for HC_ACTION, lparam points to a KBDLLHOOKSTRUCT valid for this call.
        let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if let Ok(mut st) = state().lock()
            && st.recording
        {
            st.events.push(Recorded {
                vk: kb.vkCode,
                scan: kb.scanCode,
                flags: kb.flags,
                extra: kb.dwExtraInfo as u64,
            });
        }
    }
    // Never swallow: the recorder only observes.
    // SAFETY: forwarding the unmodified hook arguments down the chain.
    unsafe { CallNextHookEx(std::ptr::null_mut() as HHOOK, code, wparam, lparam) }
}

/// A running recorder (its hook thread). Dropping it does not stop it; call [`Recorder::stop`].
pub struct Recorder {
    thread: Option<JoinHandle<()>>,
    tid: u32,
}

impl Recorder {
    /// Install the hook on a fresh thread and return once it is ready, or `None` on failure.
    pub fn start() -> Option<Recorder> {
        let (tx, rx) = channel::<Option<u32>>();
        let thread = std::thread::Builder::new()
            .name("ku-e2e-recorder".into())
            .spawn(move || {
                // SAFETY: MSG is plain data.
                let mut msg: MSG = unsafe { std::mem::zeroed() };
                // SAFETY: creates this thread's message queue (required before a LL hook callback can
                // be delivered here).
                unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE) };
                // SAFETY: a global low-level keyboard hook with our callback; module handle of this exe.
                let hook = unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), GetModuleHandleW(std::ptr::null()), 0)
                };
                if hook.is_null() {
                    let _ = tx.send(None);
                    return;
                }
                // SAFETY: no preconditions.
                let _ = tx.send(Some(unsafe { GetCurrentThreadId() }));
                loop {
                    // SAFETY: valid MSG buffer; null hwnd = all messages of this thread.
                    let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
                    if r == 0 || r == -1 || msg.message == WM_STOP {
                        break;
                    }
                    // SAFETY: standard dispatch.
                    unsafe { TranslateMessage(&msg) };
                }
                // SAFETY: removing the hook we installed.
                unsafe { UnhookWindowsHookEx(hook) };
            })
            .ok()?;
        match rx.recv() {
            Ok(Some(tid)) => Some(Recorder { thread: Some(thread), tid }),
            _ => {
                let _ = thread.join();
                None
            }
        }
    }

    /// Discard anything captured so far and begin recording.
    pub fn reset(&self) {
        if let Ok(mut st) = state().lock() {
            st.events.clear();
            st.recording = true;
        }
    }

    /// Stop recording and return what was captured since the last [`reset`](Recorder::reset).
    pub fn take(&self) -> Vec<Recorded> {
        match state().lock() {
            Ok(mut st) => {
                st.recording = false;
                std::mem::take(&mut st.events)
            }
            Err(_) => Vec::new(),
        }
    }

    /// Unhook and join the recorder thread.
    pub fn stop(&mut self) {
        if let Some(t) = self.thread.take() {
            // SAFETY: posting to the recorder thread; harmless if it already exited.
            unsafe { PostThreadMessageW(self.tid, WM_STOP, 0, 0) };
            let _ = t.join();
        }
    }
}
