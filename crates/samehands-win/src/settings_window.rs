//! Opening the settings window from the tray. The worker runs as administrator and the window must
//! not, so it is started as a child of the user's shell and gets the shell's rights.

use crate::elevate::quote;
use crate::paths::SETTINGS_EXE;
use crate::util::{OwnedHandle, last_error, now_ms, wide};
use crate::winops;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    InitializeProcThreadAttributeList, OpenProcess, PROC_THREAD_ATTRIBUTE_PARENT_PROCESS,
    PROCESS_CREATE_PROCESS, PROCESS_INFORMATION, STARTUPINFOEXW, UpdateProcThreadAttribute,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, GetShellWindow};

/// How long a started window may take to appear; until then no click starts it again.
const START_MS: u64 = 5000;

pub struct SettingsWindow {
    config: Option<PathBuf>,
    /// When it was started, until its window is there.
    started: Option<u64>,
}

impl SettingsWindow {
    /// `config`: the folder Same Hands was told to use, if any.
    pub fn new(config: Option<PathBuf>) -> SettingsWindow {
        SettingsWindow { config, started: None }
    }

    /// Bring the window to the front, or start it.
    pub fn open(&mut self) -> Result<(), String> {
        if self.started.is_some() || winops::bring_forward(SETTINGS_EXE) {
            return Ok(());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(SETTINGS_EXE);
        if !exe.exists() {
            return Err(format!("{} is missing.", exe.display()));
        }
        let args = self.config.iter().flat_map(|c| ["--config".into(), c.display().to_string()]);
        start_as_user(&exe, &args.collect::<Vec<_>>())?;
        self.started = Some(now_ms());
        Ok(())
    }

    /// Called several times a second: a window that was just started comes to the front, also when
    /// Windows did not let it do so by itself.
    pub fn tick(&mut self) {
        let late = |t| now_ms().saturating_sub(t) >= START_MS;
        if self.started.is_some_and(|t| winops::bring_forward(SETTINGS_EXE) || late(t)) {
            self.started = None;
        }
    }
}

/// Start `exe` with the rights of the user's shell, whatever this process may do. The new process may
/// take the foreground.
fn start_as_user(exe: &Path, args: &[String]) -> Result<OwnedHandle, String> {
    let failed = |what: &str| format!("{what} (error {})", last_error());
    // SAFETY: plain query; null without a shell.
    let pid = winops::window_pid(unsafe { GetShellWindow() });
    if pid == 0 {
        return Err("The Windows desktop is not running.".into());
    }
    // SAFETY: plain open with the one right needed; closed on drop.
    let shell = OwnedHandle(unsafe { OpenProcess(PROCESS_CREATE_PROCESS, 0, pid) });
    if !shell.is_valid() {
        return Err(failed("The Windows desktop cannot be used"));
    }
    let mut size = 0usize;
    // SAFETY: with a null list the call only writes the size that one attribute needs.
    unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size) };
    let mut list = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
    let list = list.as_mut_ptr().cast();
    // SAFETY: a buffer of at least the size asked for, aligned to a pointer.
    if unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut size) } == 0 {
        return Err(failed("The window cannot be prepared"));
    }
    let line = std::iter::once(quote(&exe.to_string_lossy())).chain(args.iter().map(|a| quote(a)));
    let mut line = wide(&line.collect::<Vec<_>>().join(" "));
    // Not the folder the logon task starts in.
    let folder = exe.parent().map(|d| wide(&d.to_string_lossy()));
    // SAFETY: plain data; null handles and pointers are valid.
    let (mut si, mut pi): (STARTUPINFOEXW, PROCESS_INFORMATION) = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    si.lpAttributeList = list;
    // SAFETY: the list is initialized; the handle value, the command line and the folder outlive both
    // calls; `cb` and the flag say that the extended structure is passed. The list is deleted once.
    let ok = unsafe {
        let ok = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_PARENT_PROCESS as usize,
            (&raw const shell.0).cast(),
            std::mem::size_of_val(&shell.0),
            std::ptr::null_mut(),
            std::ptr::null(),
        ) != 0
            && CreateProcessW(
                std::ptr::null(),
                line.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT | CREATE_NO_WINDOW,
                std::ptr::null(),
                folder.as_ref().map_or(std::ptr::null(), |f| f.as_ptr()),
                (&raw const si).cast(),
                &mut pi,
            ) != 0;
        let error = (!ok).then(|| failed("The window did not start"));
        DeleteProcThreadAttributeList(list);
        error.map_or(Ok(()), Err)
    };
    ok?;
    drop(OwnedHandle(pi.hThread));
    // SAFETY: plain call; without the right to do so it changes nothing.
    unsafe { AllowSetForegroundWindow(pi.dwProcessId) };
    Ok(OwnedHandle(pi.hProcess))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::{GetProcessId, WaitForSingleObject};

    /// The parent is what gives the window the user's rights instead of the administrator's.
    #[test]
    fn a_program_starts_as_a_child_of_the_shell() {
        // SAFETY: plain query.
        let shell = winops::window_pid(unsafe { GetShellWindow() });
        if shell == 0 {
            return; // a build machine without a desktop
        }
        let ping = crate::paths::system32().join("ping.exe");
        let child = start_as_user(&ping, &["-n".into(), "2".into(), "127.0.0.1".into()]).unwrap();
        // SAFETY: valid process handle.
        let pid = unsafe { GetProcessId(child.0) };
        let parent = crate::coexist::processes().into_iter().find(|p| p.pid == pid).map(|p| p.parent);
        assert_eq!(parent, Some(shell));
        // SAFETY: as above.
        unsafe { WaitForSingleObject(child.0, 5000) };
    }
}
