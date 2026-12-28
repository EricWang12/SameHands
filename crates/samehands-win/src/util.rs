//! Small Win32 helpers.

use crate::registry;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows_sys::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::System::WindowsProgramming::GetUserNameW;

/// Null-terminated UTF-16.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// UTF-16 buffer (possibly null-terminated) to String.
pub fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Copy `s` into a fixed UTF-16 array, truncating and null-terminating.
pub fn copy_wide<const N: usize>(dst: &mut [u16; N], s: &str) {
    let mut i = 0;
    for u in s.encode_utf16() {
        if i + 1 >= N {
            break;
        }
        dst[i] = u;
        i += 1;
    }
    dst[i] = 0;
}

#[inline]
pub fn now_ms() -> u64 {
    // SAFETY: no arguments, no preconditions.
    unsafe { GetTickCount64() }
}

/// The build number of Windows; Windows 11 starts at 22000.
pub fn windows_build() -> Option<u32> {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    registry::get_string(registry::Hive::LocalMachine, key, "CurrentBuildNumber")?.parse().ok()
}

pub fn last_error() -> u32 {
    // SAFETY: no preconditions.
    unsafe { GetLastError() }
}

/// An owned handle closed on drop.
pub struct OwnedHandle(pub HANDLE);

impl OwnedHandle {
    pub fn is_valid(&self) -> bool {
        !self.0.is_null() && self.0 as isize != -1
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if self.is_valid() {
            // SAFETY: we own the handle and close it exactly once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

// SAFETY: kernel handles may be used from any thread.
unsafe impl Send for OwnedHandle {}
// SAFETY: as above; no interior state on our side.
unsafe impl Sync for OwnedHandle {}

/// A thread's membership in COM's multithreaded apartment, left on drop when it was joined.
pub(crate) struct ComApartment {
    joined: bool,
}

impl ComApartment {
    /// To be called once, before the thread uses COM.
    pub(crate) fn join() -> Self {
        // SAFETY: the reserved argument must be null.
        let hr = unsafe { CoInitializeEx(std::ptr::null(), COINIT_MULTITHREADED as u32) };
        if hr < 0 {
            let thread = std::thread::current();
            crate::log_warn!(
                "COM initialization failed ({hr:#x}) on {}",
                thread.name().unwrap_or("a thread")
            );
        }
        // S_OK and S_FALSE (already initialized) both need a matching CoUninitialize.
        Self { joined: hr >= 0 }
    }
}

impl Drop for ComApartment {
    fn drop(&mut self) {
        if self.joined {
            // SAFETY: balances the successful CoInitializeEx in `join`, on the same thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// Is this process running with an elevated (High IL admin) token?
pub fn is_elevated() -> bool {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: valid out pointer; GetCurrentProcess returns a pseudo-handle.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    let token = OwnedHandle(token);
    let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut len = 0u32;
    // SAFETY: buffer and size match TOKEN_ELEVATION; token is valid.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        )
    };
    ok != 0 && elev.TokenIsElevated != 0
}

/// The SID of the account that this process runs as (S-1-5-21-...).
pub fn user_sid() -> Option<String> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: valid out pointer; GetCurrentProcess returns a pseudo-handle.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let token = OwnedHandle(token);
    // TOKEN_USER and the SID behind it; aligned for the pointer in it.
    let mut buf = [0u64; 32];
    let mut len = 0u32;
    // SAFETY: a valid token, a buffer with its size in bytes.
    let ok = unsafe {
        let size = std::mem::size_of_val(&buf) as u32;
        GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr() as *mut _, size, &mut len)
    };
    if ok == 0 {
        return None;
    }
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: the call above filled in a TOKEN_USER whose SID lies in the same buffer.
    let ok = unsafe { ConvertSidToStringSidW((*(buf.as_ptr() as *const TOKEN_USER)).User.Sid, &mut text) };
    if ok == 0 {
        return None;
    }
    // SAFETY: a null-terminated text that Windows allocated for us; freed once, after the copy.
    unsafe {
        let n = (0..).take_while(|i| *text.add(*i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text as *mut _);
        Some(sid)
    }
}

/// Let Windows delete a file, or an empty folder, while it starts the next time. For elevated callers.
pub fn delete_at_restart(path: &std::path::Path) -> bool {
    let name = wide(&path.to_string_lossy());
    // SAFETY: a null-terminated path; no new name means deleting.
    unsafe { MoveFileExW(name.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) != 0 }
}

/// The account's name, which is also the name of its folder in `%ProgramData%\samehands`. From Windows, not
/// from the variable `USERNAME`: the user's programs can change that one, into another path even.
pub fn user_name() -> String {
    // The longest name (UNLEN) and its end.
    let mut buf = [0u16; 257];
    let mut len = buf.len() as u32;
    // SAFETY: a buffer with its size in characters.
    let ok = unsafe { GetUserNameW(buf.as_mut_ptr(), &mut len) };
    let name = if ok != 0 { from_wide(&buf) } else { String::new() };
    if name.is_empty() { "user".into() } else { name }
}

/// A named event that others can look for as long as the handle lives.
pub fn create_named_event(name: &str) -> OwnedHandle {
    let w = wide(name);
    // SAFETY: valid name; manual-reset, initially non-signaled; handle closed by OwnedHandle.
    OwnedHandle(unsafe {
        windows_sys::Win32::System::Threading::CreateEventW(std::ptr::null(), 1, 0, w.as_ptr())
    })
}

/// Does anyone hold this named event open?
pub fn named_event_exists(name: &str) -> bool {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let w = wide(name);
    // SAFETY: valid name; handle closed by OwnedHandle.
    let h = unsafe { windows_sys::Win32::System::Threading::OpenEventW(SYNCHRONIZE, 0, w.as_ptr()) };
    OwnedHandle(h).is_valid()
}

/// Set a named event if it exists (returns false if nobody created it).
pub fn signal_named_event(name: &str) -> bool {
    use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent};
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    let w = wide(name);
    // SAFETY: valid name; handle closed by OwnedHandle.
    let h = OwnedHandle(unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, w.as_ptr()) });
    if !h.is_valid() {
        return false;
    }
    // SAFETY: valid event handle with modify rights.
    unsafe { SetEvent(h.0) != 0 }
}

/// Unix seconds now.
pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Boot time in unix seconds (system time minus uptime). A Fast Startup boot does not reset it.
pub fn boot_time_unix() -> u64 {
    unix_now().saturating_sub(now_ms() / 1000)
}

#[cfg(test)]
mod tests {
    use super::{user_name, user_sid, windows_build};

    #[test]
    fn the_account_is_the_one_windows_names() {
        let out = std::process::Command::new("whoami").args(["/user", "/fo", "csv", "/nh"]).output().unwrap();
        let line = String::from_utf8_lossy(&out.stdout).trim().replace('"', "");
        let (name, sid) = line.rsplit_once(',').unwrap();
        assert_eq!(user_sid().as_deref(), Some(sid));
        assert_eq!(user_name().to_lowercase(), name.rsplit('\\').next().unwrap().to_lowercase());
    }

    #[test]
    fn the_build_number_is_the_one_windows_names() {
        let ver = std::process::Command::new("cmd").args(["/c", "ver"]).output().unwrap();
        let ver = String::from_utf8_lossy(&ver.stdout).into_owned();
        let build = windows_build().unwrap();
        assert!(ver.contains(&format!(".{build}")), "{build} in {ver}");
    }
}
