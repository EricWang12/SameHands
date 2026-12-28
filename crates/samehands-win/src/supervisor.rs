//! The supervisor (design §4.16, D11): default mode of `samehandsd`. Spawns the worker with an
//! inherited GuardianBlock, waits; on an abnormal exit or a stale heartbeat it sends key-ups for
//! every ledger slot, then restarts the worker with backoff (1/5/30 s). Three crashes in 120 s:
//! stop, tell the user the keyboard is back to normal, exit 0.

use crate::guardian::Guardian;
use crate::util::{OwnedHandle, now_ms, wide};
use samehands_host::watchdog::Silence;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateMutexW, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION, ResetEvent,
    STARTUPINFOW, TerminateProcess, WaitForMultipleObjects, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MessageBoxW};

/// So many seconds without a new heartbeat: the worker hangs.
const WORKER_SILENT: u32 = 10;

#[derive(Clone, Debug, Default)]
pub struct SupervisorOptions {
    pub config_dir: Option<PathBuf>,
    /// Test-only: passed straight through to the worker it spawns (see [`WorkerOptions::e2e_input`]).
    pub e2e_input: bool,
}

fn single_instance() -> Option<OwnedHandle> {
    let name = wide(&format!("Local\\samehandsd-supervisor-{}", crate::util::user_name()));
    // SAFETY: named mutex; we keep the handle for the process lifetime.
    let h = OwnedHandle(unsafe { CreateMutexW(std::ptr::null(), 1, name.as_ptr()) });
    if !h.is_valid() || crate::util::last_error() == ERROR_ALREADY_EXISTS {
        return None;
    }
    Some(h)
}

fn spawn_worker(g: &Guardian, opts: &SupervisorOptions) -> Result<OwnedHandle, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut cmd = format!(
        "\"{}\" --worker --guardian {} --supervisor-pid {}",
        exe.display(),
        g.handle.0 as usize,
        std::process::id()
    );
    if let Some(d) = &opts.config_dir {
        cmd.push_str(&format!(" --config \"{}\"", d.display()));
    }
    if opts.e2e_input {
        // Test-only: the worker re-parses this (feature-gated) so it, too, enters e2e input mode.
        cmd.push_str(" --e2e-input");
    }
    let mut cmdw = wide(&cmd);
    // SAFETY: plain data structures.
    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    // SAFETY: plain data.
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: valid mutable command line; handles inherited so the worker can map the block.
    let ok = unsafe {
        CreateProcessW(
            std::ptr::null(),
            cmdw.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            CREATE_NO_WINDOW,
            std::ptr::null(),
            std::ptr::null(),
            &si,
            &mut pi,
        )
    };
    if ok == 0 {
        return Err(format!("starting the worker failed (error {})", crate::util::last_error()));
    }
    drop(OwnedHandle(pi.hThread));
    Ok(OwnedHandle(pi.hProcess))
}

fn recover(g: &Guardian) {
    let entries = g.entries();
    if entries.is_empty() {
        return;
    }
    log_warn!("releasing {} key(s) the worker left down", entries.len());
    crate::runtime::recovery_release(&entries, 0xE8);
    std::thread::sleep(std::time::Duration::from_millis(500));
    // A second pass in case the secure desktop swallowed the first.
    crate::runtime::recovery_release(&entries, 0xE8);
    g.clear_all();
}

pub fn run_supervisor(opts: SupervisorOptions) -> i32 {
    // Somebody may have deleted the folder since the installation. Whoever makes it again decides who may
    // write in it, so it has to be us, with the right rights, before anything is written.
    if crate::util::is_elevated() {
        let _ = crate::shared_folder::protect().and_then(|()| crate::shared_folder::protect_own_part());
    }
    crate::logging::init("samehandsd-supervisor", false);
    let Some(_mutex) = single_instance() else {
        // Another supervisor runs for this user: nothing to do.
        return 0;
    };
    let Some(g) = Guardian::create() else {
        log_error!("cannot create the guardian block");
        return 2;
    };
    let evt = crate::worker::open_shutdown_event();
    // SAFETY: valid event handle; a stop from a previous run must not stop us now.
    unsafe { ResetEvent(evt.0) };
    log_info!("supervisor {} started", samehands_core::VERSION);
    if opts.e2e_input {
        log_warn!(
            "E2E INPUT MODE: this daemon treats the e2e driver's tagged injections as physical keys \
             and runs the engine Active without the Scancode Map. TEST BUILD ONLY; never install it."
        );
    }
    let mut crashes: Vec<u64> = Vec::new();
    loop {
        g.block().heartbeat_ms.store(0, Ordering::Release);
        g.block().state.store(0, Ordering::Release);
        let proc = match spawn_worker(&g, &opts) {
            Ok(p) => p,
            Err(e) => {
                log_error!("{e}");
                return 2;
            }
        };
        let mut silence = Silence::default();
        let code = loop {
            let handles = [proc.0, evt.0];
            // SAFETY: two valid handles; 1 s timeout.
            let w = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, 1000) };
            if w == WAIT_OBJECT_0 {
                let mut code = 1u32;
                // SAFETY: valid process handle.
                unsafe { GetExitCodeProcess(proc.0, &mut code) };
                break code;
            }
            if w == WAIT_OBJECT_0 + 1 {
                log_info!("stop requested");
                // The worker watches the same event; give it time to release and exit.
                // SAFETY: valid process handle.
                if unsafe { WaitForSingleObject(proc.0, 5000) } == WAIT_TIMEOUT {
                    // SAFETY: valid process handle.
                    unsafe { TerminateProcess(proc.0, 5) };
                    recover(&g);
                }
                return 0;
            }
            // Heartbeat: the worker's main thread stamps it every 500 ms. Only a full wait is a look.
            let hb = g.block().heartbeat_ms.load(Ordering::Acquire);
            if w == WAIT_TIMEOUT && hb != 0 && silence.look(hb) >= WORKER_SILENT {
                log_error!("worker heartbeat stale for 10 s: terminating it");
                // SAFETY: valid process handle.
                unsafe { TerminateProcess(proc.0, 4) };
                // SAFETY: valid process handle.
                unsafe { WaitForSingleObject(proc.0, 2000) };
                break 4;
            }
        };
        if code == 0 {
            log_info!("worker exited normally");
            return 0;
        }
        log_error!("worker exited with code {code}");
        recover(&g);
        let now = now_ms();
        crashes.retain(|t| now.saturating_sub(*t) < 120_000);
        crashes.push(now);
        if crashes.len() >= 3 {
            let text = wide(
                "Same Hands stopped after repeated errors. You can type as usual. Keys with a new place keep it, so a Cmd key acts as Ctrl.\n\nLogs: %ProgramData%\\samehands\\<you>\\logs",
            );
            let cap = wide("Same Hands");
            // SAFETY: valid strings.
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    text.as_ptr(),
                    cap.as_ptr(),
                    MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
                )
            };
            return 0;
        }
        let backoff = match crashes.len() {
            1 => 1,
            2 => 5,
            _ => 30,
        };
        // SAFETY: valid event handle; doubles as an interruptible sleep.
        if unsafe { WaitForSingleObject(evt.0, backoff * 1000) } == WAIT_OBJECT_0 {
            return 0;
        }
    }
}
