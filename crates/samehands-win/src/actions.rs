//! Action thread (T3, design §6.2): the M1 `Call` set. Allowed Win32 calls: LockWorkStation,
//! GetForegroundWindow/GetAncestor/IsZoomed/PostMessageW(WM_SYSCOMMAND), GetKeyState + one
//! Num Lock tap, and the app-level window operations of [`crate::winops`] (window enumeration and
//! queries, each window's AppUserModelID through `SHGetPropertyStoreForWindow`, `WM_SYSCOMMAND`
//! posts, asynchronous z-order changes and an activation). For those the thread creates its
//! message queue and joins COM's multithreaded apartment at start.
//!
//! Waiting: no call here waits on another app's thread except one, winops' activation retry. When
//! Windows refuses `SetForegroundWindow` (the foreground lock), it retries attached to the input of
//! the window in front, and while attached the switch waits until that window's thread handles the
//! activation messages. The retry is skipped when Windows reports that window or the target hung
//! (no messages handled for about 5 s). A thread that has been busy for less than that, or stops
//! responding in between, holds this thread until it handles messages again or exits; the Calls
//! queued behind it then run late, each against whatever window is in front when it runs.
//! Same Hands' own operations go to the main thread.

use crate::runtime::{Shared, UiEvent};
use crate::util::ComApartment;
use samehands_core::Key;
use samehands_core::binding::{Call, SysCmd};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender};
use windows_sys::Win32::System::Shutdown::LockWorkStation;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_NUMLOCK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOTOWNER, GetAncestor, GetForegroundWindow, IsZoomed, PostMessageW, SC_CLOSE, SC_MAXIMIZE,
    SC_MINIMIZE, SC_RESTORE, WM_SYSCOMMAND,
};

pub fn execute(call: Call, shared: &Shared, ui: &SyncSender<UiEvent>) {
    match call {
        Call::Lock => {
            // SAFETY: no preconditions; the engine already waited for every key to be up.
            if unsafe { LockWorkStation() } == 0 {
                crate::log_warn!("LockWorkStation failed (error {})", crate::util::last_error());
            }
        }
        Call::Syscommand(cmd) => {
            // SAFETY: plain window queries; a stale hwnd only makes PostMessage fail.
            unsafe {
                let fg = GetForegroundWindow();
                if fg.is_null() {
                    return;
                }
                let root = GetAncestor(fg, GA_ROOTOWNER);
                let target = if root.is_null() { fg } else { root };
                let sc = match cmd {
                    SysCmd::Minimize => SC_MINIMIZE,
                    SysCmd::Close => SC_CLOSE,
                    SysCmd::MaximizeToggle | SysCmd::FullscreenToggle => {
                        if IsZoomed(target) != 0 {
                            SC_RESTORE
                        } else {
                            SC_MAXIMIZE
                        }
                    }
                };
                PostMessageW(target, WM_SYSCOMMAND, sc as usize, 0);
            }
        }
        Call::EnsureNumLock => {
            // SAFETY: plain key-state query.
            let on = unsafe { GetKeyState(VK_NUMLOCK as i32) } & 1 != 0;
            if !on {
                crate::runtime::inject_tap_noseq(shared, Key::NumLock);
            }
        }
        Call::SameHands(op) => {
            let _ = ui.try_send(UiEvent::Op(op));
        }
        Call::App(op) => crate::winops::execute(op),
        // VK_SLEEP is the M1 path (a catalog chord); the builtin arrives only if spike K7 fails. Task
        // Manager has keys of its own here.
        Call::Sleep | Call::TaskManager => {
            crate::log_warn!("{call:?} is not available in this build");
        }
    }
}

pub fn spawn_action_thread(
    rx: Receiver<Call>,
    shared: Arc<Shared>,
    ui: SyncSender<UiEvent>,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("ku-actions".into())
        .spawn(move || {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MSG, PM_NOREMOVE, PeekMessageW, WM_USER};
            // Give this thread a message queue up front: AttachThreadInput, which winops uses to
            // bring a window forward under the foreground lock, fails for a thread without one.
            let mut msg = MSG::default();
            // SAFETY: `msg` is a valid out buffer; with PM_NOREMOVE and a WM_USER-only filter the
            // call removes nothing, and its only effect is creating this thread's message queue.
            unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE) };
            // Join COM once, for winops: it reads each window's AppUserModelID through an
            // IPropertyStore, and COM interfaces are used on threads that initialized COM. Without
            // it a future Windows could fail those reads, and an app id that cannot be read makes
            // the app the front window alone. The multithreaded apartment, not a single-threaded
            // one: this thread never pumps messages for COM, which an STA must do; the store is an
            // in-process object used only here.
            let _com = ComApartment::join();
            while let Ok(call) = rx.recv() {
                let _ =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| execute(call, &shared, &ui)));
            }
        })
        .expect("spawn action thread")
}
