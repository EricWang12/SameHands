//! What the running engine is doing, for the settings app. The worker writes it into the title of
//! its hidden window: any program of the same desktop may read a title, also from an elevated
//! process, and it is gone with the process. No file, so nothing for others to tamper with.

use crate::util::{from_wide, wide};
pub use samehands_host::switch::Mode;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowTextW, SetWindowTextW};

/// Window class of the worker's hidden main window.
pub const CLASS: &str = "samehandsd-main";
const PREFIX: &str = "samehands: ";

fn title(mode: Mode) -> String {
    format!("{PREFIX}{}", mode.name())
}

fn from_title(t: &str) -> Option<Mode> {
    Mode::from_name(t.strip_prefix(PREFIX)?)
}

pub(crate) fn publish(hwnd: HWND, mode: Mode) {
    let t = wide(&title(mode));
    // SAFETY: our own window and a null-terminated string.
    unsafe { SetWindowTextW(hwnd, t.as_ptr()) };
}

/// The state of the engine on this desktop; `None` if it is not running (or still starting).
pub fn read() -> Option<Mode> {
    read_class(CLASS)
}

fn read_class(class: &str) -> Option<Mode> {
    let class = wide(class);
    // SAFETY: null-terminated class name, any title.
    let hwnd = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    if hwnd.is_null() {
        return None;
    }
    let mut buf = [0u16; 64];
    // SAFETY: buffer and length match. For a window of another process this reads the stored title
    // and sends no message, so a busy or elevated engine cannot block it.
    unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    from_title(&from_wide(&buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WNDCLASSW, WS_OVERLAPPED,
    };

    #[test]
    fn titles_round_trip_and_others_are_ignored() {
        for (m, _) in Mode::ALL {
            assert_eq!(from_title(&title(m)), Some(m));
        }
        for t in ["samehands", "", "samehands: ", "samehands: activex"] {
            assert_eq!(from_title(t), None);
        }
    }

    #[test]
    fn a_hidden_window_reports_its_mode_until_it_is_gone() {
        // Of this process alone: another run of the tests may have its window open.
        let name = &format!("samehands-engine-state-test-{}", std::process::id());
        assert_eq!(read_class(name), None);
        let class = wide(name);
        // SAFETY: plain data; the callback is the default window procedure.
        let mut wc: WNDCLASSW = unsafe { std::mem::zeroed() };
        wc.lpfnWndProc = Some(DefWindowProcW);
        wc.lpszClassName = class.as_ptr();
        // SAFETY: a hidden window of this test's own class, destroyed below.
        let hwnd = unsafe {
            wc.hInstance = GetModuleHandleW(std::ptr::null());
            RegisterClassW(&wc);
            let none = std::ptr::null_mut();
            CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                none,
                none,
                wc.hInstance,
                std::ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        assert_eq!(read_class(name), None, "a title that says nothing");
        publish(hwnd, Mode::Paused);
        assert_eq!(read_class(name), Some(Mode::Paused));
        // SAFETY: our own window.
        unsafe { DestroyWindow(hwnd) };
        assert_eq!(read_class(name), None);
    }
}
