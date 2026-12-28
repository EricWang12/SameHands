//! Window and process helpers for the driver: its own test window, foreground control, window
//! enumeration (by class or process), the message pump used while waiting, and process listing /
//! termination for the recovery suite. Every `unsafe` block is a plain Win32 query or a call on a
//! window/handle that only fails (never corrupts) if the target is gone.

use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_TERMINATE, TerminateProcess,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEINPUT, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows,
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible, MSG, PM_REMOVE,
    PeekMessageW, PostMessageW, RegisterClassW, SC_CLOSE, SC_KEYMENU, SW_RESTORE, SetForegroundWindow,
    ShowWindow, ShowWindowAsync, TranslateMessage, WM_SYSCOMMAND, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};
use windows_sys::core::BOOL;

const SW_SHOWNORMAL: i32 = 1;
const CW_USEDEFAULT: i32 = i32::MIN; // 0x80000000 as i32

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// A process handle closed on drop.
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: we own the handle and close it once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Dispatch pending messages for roughly `ms` milliseconds so the driver's window and timers stay
/// responsive while we wait for Same Hands to finish reacting.
pub fn pump_messages(ms: u64) {
    let until = Instant::now() + Duration::from_millis(ms);
    loop {
        // SAFETY: MSG is plain data.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: valid buffer; PM_REMOVE pulls one message if present.
        while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            // SAFETY: standard dispatch of a message we own.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if Instant::now() >= until {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The class name of the driver's own test window.
pub const TEST_CLASS: &str = "samehands-e2e-test-window";

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: usize,
    lparam: isize,
) -> windows_sys::Win32::Foundation::LRESULT {
    // Alt alone opens the window's menu, and Windows then waits in there for the next key. This thread is
    // the one that would press it.
    if msg == WM_SYSCOMMAND && (wparam as u32 & 0xFFF0) == SC_KEYMENU {
        return 0;
    }
    // SAFETY: default processing for every other message; we keep no per-window state.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Create and show the driver's own top-level window. Returns null on failure.
pub fn create_test_window() -> HWND {
    let class = wide(TEST_CLASS);
    // SAFETY: module handle of this exe.
    let hinst = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class.as_ptr(),
    };
    // SAFETY: valid class description; the name outlives the call.
    unsafe { RegisterClassW(&wc) };
    let title = wide("Same Hands e2e driver");
    // SAFETY: valid class and title pointers; a visible overlapped window.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            400,
            200,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    };
    if !hwnd.is_null() {
        // SAFETY: valid window.
        unsafe { ShowWindow(hwnd, SW_SHOWNORMAL) };
        pump_messages(50);
    }
    hwnd
}

pub fn destroy_window(hwnd: HWND) {
    if !hwnd.is_null() {
        // SAFETY: destroying a window this process owns.
        unsafe { DestroyWindow(hwnd) };
    }
}

/// Bring `hwnd` to the foreground. Returns whether it holds the foreground afterwards.
pub fn focus(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    if is_iconic(hwnd) {
        // SAFETY: async restore posted to the window's own thread.
        unsafe { ShowWindowAsync(hwnd, SW_RESTORE) };
    }
    let until = Instant::now() + Duration::from_millis(6000);
    // A window that has just been opened may still come to the front by itself, so ours has to stay there.
    let mut since = None;
    loop {
        let front = foreground();
        if front == hwnd {
            if since.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(250) {
                return true;
            }
            pump_messages(20);
            continue;
        }
        since = None;
        // SAFETY: plain calls; under the foreground lock they fail without waiting. Only who has just made
        // input may choose the window in front: an empty mouse event counts. The window in front has the
        // right too, so the second try shares its input.
        unsafe {
            let nothing = MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: 0, time: 0, dwExtraInfo: 0 };
            let input = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: nothing } };
            SendInput(1, &input, size_of::<INPUT>() as i32);
            BringWindowToTop(hwnd);
            if SetForegroundWindow(hwnd) == 0 {
                let (this, other) =
                    (GetCurrentThreadId(), GetWindowThreadProcessId(front, std::ptr::null_mut()));
                if other != 0 && other != this && AttachThreadInput(this, other, 1) != 0 {
                    SetForegroundWindow(hwnd);
                    AttachThreadInput(this, other, 0);
                }
            }
        }
        pump_messages(60);
        if Instant::now() >= until {
            return false;
        }
    }
}

/// What is in front, for the report.
pub fn front_name() -> String {
    let front = foreground();
    if front.is_null() { "nothing".into() } else { format!("{} {front:p}", class_name(front)) }
}

pub fn foreground() -> HWND {
    // SAFETY: no preconditions.
    unsafe { GetForegroundWindow() }
}

pub fn is_iconic(hwnd: HWND) -> bool {
    // SAFETY: plain query; a destroyed window reads as not minimized.
    unsafe { IsIconic(hwnd) != 0 }
}

pub fn is_visible(hwnd: HWND) -> bool {
    // SAFETY: plain query.
    unsafe { IsWindowVisible(hwnd) != 0 }
}

pub fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: the buffer and its length in characters.
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n > 0 { from_wide(&buf[..(n as usize).min(buf.len())]) } else { String::new() }
}

/// Post `WM_SYSCOMMAND(SC_CLOSE)` to a window (never waits on its thread).
pub fn close_window(hwnd: HWND) {
    // SAFETY: plain post; a gone or shielded window only makes it fail.
    unsafe { PostMessageW(hwnd, WM_SYSCOMMAND, SC_CLOSE as usize, 0) };
}

/// Every visible top-level window, top of the z-order first.
pub fn top_level_windows() -> Vec<HWND> {
    let mut out: Vec<HWND> = Vec::with_capacity(256);
    // SAFETY: `collect` only pushes into `out`, whose address travels in the LPARAM; EnumWindows
    // calls it synchronously on this thread, so `out` outlives every callback.
    unsafe { EnumWindows(Some(collect), &mut out as *mut Vec<HWND> as LPARAM) };
    out.retain(|&h| is_visible(h));
    out
}

/// EnumWindows callback: append `hwnd` to the `Vec<HWND>` whose address is `lparam`.
///
/// # Safety
/// `lparam` must be the address of a live `Vec<HWND>` that nothing else touches during the
/// enumeration (as [`top_level_windows`] passes it).
unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: per the contract, `lparam` is the live, otherwise-unaccessed `Vec<HWND>`.
    let out = unsafe { &mut *(lparam as *mut Vec<HWND>) };
    if out.try_reserve(1).is_err() {
        return 0;
    }
    out.push(hwnd);
    1
}

/// Visible top-level windows of class `class`.
pub fn windows_by_class(class: &str) -> Vec<HWND> {
    top_level_windows().into_iter().filter(|&h| class_name(h) == class).collect()
}

/// Is the (physical or injected) async state of virtual key `vk` down?
pub fn async_down(vk: i32) -> bool {
    // SAFETY: plain query of the async key state.
    (unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000) != 0
}

/// One process in the snapshot: (pid, parent pid, lower-case exe name).
pub fn process_list() -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    // SAFETY: snapshot of all processes; the handle is closed by `Handle`.
    let snap = Handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) });
    if snap.0.is_null() || snap.0 as isize == -1 {
        return out;
    }
    // SAFETY: PROCESSENTRY32W is plain data; dwSize must be set before the first call.
    let mut pe: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: valid snapshot handle and entry buffer.
    let mut ok = unsafe { Process32FirstW(snap.0, &mut pe) };
    while ok != 0 {
        out.push((pe.th32ProcessID, pe.th32ParentProcessID, from_wide(&pe.szExeFile).to_ascii_lowercase()));
        // SAFETY: as above.
        ok = unsafe { Process32NextW(snap.0, &mut pe) };
    }
    out
}

/// Pids of `exe` (lower-case name) whose parent is `parent_pid`.
pub fn children_named(parent_pid: u32, exe: &str) -> Vec<u32> {
    let exe = exe.to_ascii_lowercase();
    process_list()
        .into_iter()
        .filter(|(_, ppid, name)| *ppid == parent_pid && *name == exe)
        .map(|(pid, _, _)| pid)
        .collect()
}

/// Terminate a process by pid. Returns whether the call succeeded.
pub fn kill(pid: u32) -> bool {
    // SAFETY: open with terminate right; the handle is closed by `Handle`.
    let h = Handle(unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) });
    if h.0.is_null() {
        return false;
    }
    // SAFETY: a valid process handle with terminate right.
    unsafe { TerminateProcess(h.0, 1) != 0 }
}
