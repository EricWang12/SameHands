//! The four suites. Each sets up its own windows/files, drives the real daemon through tagged
//! injection, checks the result against the engine's prediction (for key streams) or the observed
//! side effect (for window and file operations), and cleans up everything it created.

use super::{daemon, inject, winutil};
use crate::render;
use crate::report::{Check, Report};
use crate::scenario;
use samehands_core::{EngineConfig, Key};
use samehands_testkit::StreamStep;
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;

const VK_MENU: i32 = 0x12;
const VK_LMENU: i32 = 0xA4;

/// How long to wait after a stream for Same Hands to finish reacting (scripts, sessions, the echo
/// barrier). Generous because the recorder only needs the final OS-visible order.
const QUIESCE_MS: u64 = 450;

fn key(hwnd: HWND) -> isize {
    hwnd as isize
}

/// Inject a testkit DSL stream as tagged physical input.
fn inject_stream(cfg: &EngineConfig, stream: &str) {
    for step in samehands_testkit::parse_stream(stream) {
        match step {
            StreamStep::Down { key, .. } => inject::phys(cfg, key, false),
            StreamStep::Up { key } => inject::phys(cfg, key, true),
            StreamStep::Wait(ms) => winutil::pump_messages(ms),
        }
    }
}

/// Poll `cond` until it holds or `timeout_ms` elapses; returns whether it held.
fn poll_until(timeout_ms: u64, mut cond: impl FnMut() -> bool) -> bool {
    let until = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if cond() {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        winutil::pump_messages(50);
    }
}

/// Spawn something, then wait for a new top-level window of `class` to appear; return it.
fn open_window(class: &str, mut spawn: impl FnMut(), timeout_ms: u64) -> Option<HWND> {
    let before: HashSet<isize> = winutil::windows_by_class(class).iter().map(|h| key(*h)).collect();
    spawn();
    let until = Instant::now() + Duration::from_millis(timeout_ms);
    loop {
        if let Some(h) = winutil::windows_by_class(class).into_iter().find(|h| !before.contains(&key(*h))) {
            winutil::pump_messages(150);
            return Some(h);
        }
        if Instant::now() >= until {
            return None;
        }
        winutil::pump_messages(150);
    }
}

fn tick() -> u64 {
    // SAFETY: no preconditions.
    unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() % 1_000_000 }
}

fn open_notepads(n: usize) -> Vec<HWND> {
    (0..n)
        .filter_map(|_| {
            open_window(
                "Notepad",
                || {
                    let _ = Command::new("notepad.exe").spawn();
                },
                8000,
            )
        })
        .collect()
}

fn open_explorer(path: &Path) -> Option<HWND> {
    let p = path.to_path_buf();
    open_window(
        "CabinetWClass",
        || {
            let _ = Command::new("explorer.exe").arg(&p).spawn();
        },
        8000,
    )
}

// ------------------------------------------------------------------------------------------------
// input
// ------------------------------------------------------------------------------------------------

pub fn input(
    report: &mut Report,
    cfg: &EngineConfig,
    recorder: &super::recorder::Recorder,
    test_window: HWND,
) {
    let needs_notepad =
        scenario::input_scenarios().iter().any(|s| s.focus == Some(("notepad.exe", "Notepad")));
    let needs_explorer =
        scenario::input_scenarios().iter().any(|s| matches!(s.focus, Some(("explorer.exe", _))));
    let notepad = needs_notepad.then(|| open_notepads(1).into_iter().next()).flatten();
    let explorer = if needs_explorer { open_explorer(&std::env::temp_dir()) } else { None };

    for s in scenario::input_scenarios() {
        let target = match s.focus {
            None => Some(test_window),
            Some(("notepad.exe", _)) => notepad,
            Some(("explorer.exe", _)) => explorer,
            Some(_) => None,
        };
        let Some(hwnd) = target else {
            report.push(Check::skip("input", s.name, "required window not available in the sandbox"));
            continue;
        };
        println!("DIAG {} before {} wants {hwnd:p} front {}", tick(), s.name, winutil::front_name());
        let there = winutil::focus(hwnd);
        println!("DIAG {} focus {there} front {}", tick(), winutil::front_name());
        if !there {
            let front = winutil::front_name();
            report.push(Check::fail("input", s.name, "its window in front", front, "nothing was typed"));
            continue;
        }
        winutil::pump_messages(80);
        recorder.reset();
        println!("DIAG {} typing, front {}", tick(), winutil::front_name());
        inject_stream(cfg, s.stream);
        winutil::pump_messages(QUIESCE_MS);
        let recorded = render::render_stream(&recorder.take());
        let expected = scenario::expected_visible(&s);
        report.push(Check::compare("input", s.name, &expected, &recorded));
    }

    for h in [notepad, explorer].into_iter().flatten() {
        winutil::close_window(h);
    }
    winutil::pump_messages(200);
}

// ------------------------------------------------------------------------------------------------
// windows
// ------------------------------------------------------------------------------------------------

pub fn windows(report: &mut Report, cfg: &EngineConfig, _recorder: &super::recorder::Recorder) {
    let notepads = open_notepads(3);
    let explorers: Vec<HWND> = (0..2).filter_map(|_| open_explorer(&std::env::temp_dir())).collect();
    if notepads.len() < 2 {
        report.push(Check::skip("windows", "setup", "could not open two notepad windows in the sandbox"));
        for h in notepads.iter().chain(explorers.iter()) {
            winutil::close_window(*h);
        }
        return;
    }
    let np_set: HashSet<isize> = notepads.iter().map(|h| key(*h)).collect();

    // ⌘` and ⇧⌘` cycle the foreground through the app's windows: every notepad window is visited.
    for (name, stream, _rev) in [
        ("cmd_backquote_cycles_app_windows", "v MetaLeft v Backquote ^ Backquote ^ MetaLeft", false),
        (
            "shift_cmd_backquote_cycles_back",
            "v ShiftLeft v MetaLeft v Backquote ^ Backquote ^ MetaLeft ^ ShiftLeft",
            true,
        ),
    ] {
        winutil::focus(notepads[0]);
        winutil::pump_messages(150);
        let mut visited: HashSet<isize> = HashSet::new();
        visited.insert(key(winutil::foreground()));
        let mut seen = vec![winutil::front_name()];
        for _ in 0..notepads.len() {
            inject_stream(cfg, stream);
            winutil::pump_messages(350);
            visited.insert(key(winutil::foreground()));
            seen.push(winutil::front_name());
        }
        let all_visited = notepads.iter().all(|h| visited.contains(&key(*h)));
        report.push(if all_visited {
            Check::pass("windows", name, "every app window visited", "every app window visited")
        } else {
            Check::fail(
                "windows",
                name,
                format!("every app window visited: {notepads:?}"),
                seen.join(", "),
                "cycle did not reach all windows",
            )
        });
    }

    // ⌥⌘H minimizes the other apps' windows (the explorers), not the notepads.
    winutil::focus(notepads[0]);
    inject_stream(cfg, "v AltLeft v MetaLeft v KeyH ^ KeyH ^ MetaLeft ^ AltLeft");
    winutil::pump_messages(QUIESCE_MS);
    let others_min = !explorers.is_empty() && explorers.iter().all(|h| winutil::is_iconic(*h));
    let notepads_up = notepads.iter().any(|h| !winutil::is_iconic(*h));
    if explorers.is_empty() {
        report.push(Check::skip("windows", "opt_cmd_h_hides_others", "no explorer window to observe"));
    } else {
        report.push(if others_min && notepads_up {
            Check::pass(
                "windows",
                "opt_cmd_h_hides_others",
                "other apps minimized, app kept",
                "other apps minimized, app kept",
            )
        } else {
            Check::fail(
                "windows",
                "opt_cmd_h_hides_others",
                "other apps minimized, app kept",
                format!("others_min={others_min}, app_up={notepads_up}"),
                "hide_others result unexpected",
            )
        });
    }

    // ⌘H minimizes every window of the app (the notepads).
    winutil::focus(notepads[0]);
    inject_stream(cfg, "v MetaLeft v KeyH ^ KeyH ^ MetaLeft");
    winutil::pump_messages(QUIESCE_MS);
    let all_min = poll_until(1500, || notepads.iter().all(|h| winutil::is_iconic(*h)));
    report.push(if all_min {
        Check::pass(
            "windows",
            "cmd_h_minimizes_app_windows",
            "all app windows minimized",
            "all app windows minimized",
        )
    } else {
        Check::fail(
            "windows",
            "cmd_h_minimizes_app_windows",
            "all app windows minimized",
            "some window not minimized",
            "minimize-all incomplete",
        )
    });

    // ⌥⌘W closes the app's windows.
    winutil::focus(notepads[0]);
    inject_stream(cfg, "v AltLeft v MetaLeft v KeyW ^ KeyW ^ MetaLeft ^ AltLeft");
    let closed =
        poll_until(2500, || winutil::windows_by_class("Notepad").iter().all(|h| !np_set.contains(&key(*h))));
    report.push(if closed {
        Check::pass(
            "windows",
            "opt_cmd_w_closes_app_windows",
            "notepad windows closed",
            "notepad windows closed",
        )
    } else {
        Check::fail(
            "windows",
            "opt_cmd_w_closes_app_windows",
            "notepad windows closed",
            "a notepad window remained",
            "close-windows incomplete",
        )
    });

    // ⌘Q in File Explorer closes nothing.
    if let Some(&ex) = explorers.first() {
        winutil::focus(ex);
        let before = winutil::windows_by_class("CabinetWClass").len();
        inject_stream(cfg, "v MetaLeft v KeyQ ^ KeyQ ^ MetaLeft");
        winutil::pump_messages(QUIESCE_MS);
        let after = winutil::windows_by_class("CabinetWClass").len();
        report.push(if after >= before {
            Check::pass(
                "windows",
                "cmd_q_in_explorer_closes_nothing",
                format!("{before} explorer window(s)"),
                format!("{after} explorer window(s)"),
            )
        } else {
            Check::fail(
                "windows",
                "cmd_q_in_explorer_closes_nothing",
                format!("{before} explorer window(s)"),
                format!("{after} explorer window(s)"),
                "Cmd+Q closed a File Explorer window",
            )
        });
    } else {
        report.push(Check::skip(
            "windows",
            "cmd_q_in_explorer_closes_nothing",
            "no explorer window available",
        ));
    }

    // Nothing ever closes the desktop or the taskbar.
    let shell_alive = !winutil::windows_by_class("Shell_TrayWnd").is_empty()
        && (!winutil::windows_by_class("Progman").is_empty()
            || !winutil::windows_by_class("WorkerW").is_empty());
    report.push(if shell_alive {
        Check::pass(
            "windows",
            "desktop_and_taskbar_survive",
            "taskbar and desktop present",
            "taskbar and desktop present",
        )
    } else {
        Check::fail(
            "windows",
            "desktop_and_taskbar_survive",
            "taskbar and desktop present",
            "a shell window is missing",
            "shell window went away during window ops",
        )
    });

    // Clean up anything the suite still owns.
    for h in winutil::windows_by_class("Notepad").into_iter().filter(|h| np_set.contains(&key(*h))) {
        winutil::close_window(h);
    }
    for h in &explorers {
        winutil::close_window(*h);
    }
    winutil::pump_messages(300);
}

// ------------------------------------------------------------------------------------------------
// safety
// ------------------------------------------------------------------------------------------------

pub fn safety(report: &mut Report, cfg: &EngineConfig, _recorder: &super::recorder::Recorder) {
    let dir = std::env::temp_dir().join(format!("samehands-e2e-safety-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    if std::fs::create_dir_all(&dir).is_err() {
        report.push(Check::skip("safety", "setup", "could not create the temp folder"));
        return;
    }
    for i in 1..=5 {
        let _ = std::fs::write(dir.join(format!("file{i}.txt")), b"Same Hands e2e test file\n");
    }
    let count = |d: &Path| std::fs::read_dir(d).map(|rd| rd.filter_map(Result::ok).count()).unwrap_or(0);

    let Some(ex) = open_explorer(&dir) else {
        report.push(Check::skip("safety", "setup", "could not open File Explorer on the temp folder"));
        let _ = std::fs::remove_dir_all(&dir);
        return;
    };
    winutil::focus(ex);
    winutil::pump_messages(300);
    // Select the first item (a fresh Explorer window has nothing selected).
    inject::tap(cfg, Key::ArrowDown);
    winutil::pump_messages(200);

    // The destructive chords Same Hands must swallow in File Explorer: nothing is deleted.
    for (name, stream) in [
        ("cmd_forward_delete_deletes_nothing", "v MetaLeft v Delete ^ Delete ^ MetaLeft"),
        ("control_d_deletes_nothing", "v ControlLeft v KeyD ^ KeyD ^ ControlLeft"),
        ("control_k_deletes_nothing", "v ControlLeft v KeyK ^ KeyK ^ ControlLeft"),
    ] {
        inject_stream(cfg, stream);
        winutil::pump_messages(QUIESCE_MS);
        let n = count(&dir);
        report.push(if n == 5 {
            Check::pass("safety", name, "5 files remain", "5 files remain")
        } else {
            Check::fail(
                "safety",
                name,
                "5 files remain",
                format!("{n} files remain"),
                "a protected chord deleted a file",
            )
        });
    }

    // ⌘⌫ moves exactly the selected file to the Recycle Bin.
    inject_stream(cfg, "v MetaLeft v Backspace ^ Backspace ^ MetaLeft");
    let moved = poll_until(2500, || count(&dir) == 4);
    let n = count(&dir);
    report.push(if moved {
        Check::pass("safety", "cmd_backspace_moves_selected_file", "4 files remain", "4 files remain")
    } else {
        Check::fail(
            "safety",
            "cmd_backspace_moves_selected_file",
            "4 files remain",
            format!("{n} files remain"),
            "Cmd+Backspace did not move exactly one file (selection may have failed)",
        )
    });

    winutil::close_window(ex);
    winutil::pump_messages(300);
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------------------------------------
// recovery
// ------------------------------------------------------------------------------------------------

pub fn recovery(
    report: &mut Report,
    cfg: &EngineConfig,
    recorder: &super::recorder::Recorder,
    test_window: HWND,
    supervisor_pid: u32,
) {
    let Some(old_worker) = daemon::worker_pid(supervisor_pid) else {
        report.push(Check::skip("recovery", "worker_kill", "no running worker (supervised daemon not up)"));
        report.push(Check::skip("recovery", "panic_chord_pauses", "no running worker"));
        return;
    };
    winutil::focus(test_window);
    winutil::pump_messages(100);

    // Hold Cmd, then start Cmd+Tab: Same Hands opens the switcher session and holds Alt.
    inject::phys(cfg, Key::MetaLeft, false);
    inject::tap(cfg, Key::Tab);
    winutil::pump_messages(250);
    let alt_held = winutil::async_down(VK_MENU) || winutil::async_down(VK_LMENU);

    // Kill the worker mid-chord; the supervisor must release the injected Alt and start a new worker.
    winutil::kill(old_worker);
    let new_worker = daemon::wait_for_new_worker(supervisor_pid, old_worker, 3000);
    let alt_released = poll_until(3000, || !winutil::async_down(VK_MENU) && !winutil::async_down(VK_LMENU));

    // Release the physical holds the dead worker never saw released.
    inject::phys(cfg, Key::MetaLeft, true);
    winutil::pump_messages(100);

    let ok = alt_held && alt_released && new_worker.is_some();
    report.push(if ok {
        Check::pass(
            "recovery",
            "worker_kill_releases_keys_and_restarts",
            "Alt released < 3 s, new worker started",
            "Alt released, new worker started",
        )
    } else {
        Check::fail(
            "recovery",
            "worker_kill_releases_keys_and_restarts",
            "Alt held then released < 3 s, new worker started",
            format!("alt_held={alt_held}, alt_released={alt_released}, new_worker={}", new_worker.is_some()),
            "supervisor recovery did not complete",
        )
    });

    // Let the new worker install its hook before the panic test.
    if daemon::wait_for_worker(supervisor_pid, 5000).is_none() {
        report.push(Check::skip("recovery", "panic_chord_pauses", "no worker after recovery"));
        return;
    }
    winutil::pump_messages(500);
    winutil::focus(test_window);

    // Panic chord (both Shifts + Esc) twice within 3 s pauses Same Hands.
    let panic = "v ShiftLeft v ShiftRight v Escape ^ Escape ^ ShiftRight ^ ShiftLeft";
    inject_stream(cfg, panic);
    inject_stream(cfg, panic);
    winutil::pump_messages(400);

    // Paused: Cmd+Left passes through untranslated (no Home translation).
    recorder.reset();
    inject_stream(cfg, "v MetaLeft v ArrowLeft ^ ArrowLeft ^ MetaLeft");
    winutil::pump_messages(QUIESCE_MS);
    let recorded = render::render_stream(&recorder.take());
    let expected = "=RCtrl↓ =Left↓ =Left↑ =RCtrl↑";
    report.push(Check::compare("recovery", "panic_chord_pauses", expected, &recorded));

    // Resume Same Hands (panic chord twice again) so the daemon is left in a clean state.
    inject_stream(cfg, panic);
    inject_stream(cfg, panic);
    winutil::pump_messages(300);
}
