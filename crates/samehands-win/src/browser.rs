//! A page of the web, in the user's browser: Same Hands itself never goes online.

use crate::util::wide;
use windows_sys::Win32::UI::Shell::{SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Only pages: Windows opens files and programs the same way.
pub fn open(page: &str) -> Result<(), String> {
    if page.strip_prefix("https://").is_none_or(str::is_empty) {
        return Err(format!("“{page}” is not a page of the web."));
    }
    let (verb, page) = (wide("open"), wide(page));
    // SAFETY: plain data.
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    // What goes wrong is told in the window.
    sei.fMask = SEE_MASK_FLAG_NO_UI;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = page.as_ptr();
    sei.nShow = SW_SHOWNORMAL;
    // SAFETY: valid structure; the strings outlive the call.
    if unsafe { ShellExecuteExW(&mut sei) } == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_but_pages_is_opened() {
        let others = ["", "notepad.exe", r"C:\Windows\notepad.exe", "file:///C:/Windows", "ms-settings:"];
        for other in others.into_iter().chain(["http://example.org", "https:", "https://"]) {
            assert!(open(other).is_err(), "{other}");
        }
    }
}
