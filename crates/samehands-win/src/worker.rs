//! The worker process (design §4.2–§4.3, §5, §7): starts T1–T5, owns the main thread (hidden
//! top-level window, tray, Raw Input liveness counts, session/power/device notifications,
//! watchdog) and shuts everything down cleanly.

use crate::coexist;
use crate::configio::{self, LastGood};
use crate::engine_state::{self, Mode};
use crate::guardian::Guardian;
use crate::paths::ConfigRoot;
use crate::runtime::{self, HookCmd, Shared, UiEvent};
use crate::scancode_map;
use crate::settings_window::SettingsWindow;
use crate::tray::{self, Click, MenuItem, Tray};
use crate::util::{OwnedHandle, now_ms, wide};
use samehands_core::binding::SameHandsOp;
use samehands_core::config::Gate;
use samehands_core::engine::pause;
use samehands_core::{Control, Convention, EngineConfig, EngineEvent, RunMode};
use samehands_host::icon::{Badge, IconState};
use samehands_host::watchdog::Silence;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleW, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows_sys::Win32::System::RemoteDesktop::WTSRegisterSessionNotification;
use windows_sys::Win32::System::Threading::{
    ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, OpenProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
    PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
    WaitForSingleObject,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_HEADER, RIDEV_DEVNOTIFY, RIDEV_INPUTSINK,
    RIM_TYPEKEYBOARD, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetMessageW, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MSG, MSGFLT_ALLOW, MessageBoxW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetTimer, TranslateMessage, WM_APP,
    WM_ENDSESSION, WM_INPUT, WM_INPUT_DEVICE_CHANGE, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_TIMER,
    WM_WTSSESSION_CHANGE, WNDCLASSW, WS_OVERLAPPED,
};

const WM_TRAY: u32 = WM_APP + 1;
const TIMER_TICK: usize = 1;
/// Between two checks of the hook and its thread.
const CHECK_MS: u64 = 500;
/// So many checks without an answer (5 s): the hook thread hangs.
const HOOK_SILENT: u32 = 10;
const SYNCHRONIZE: u32 = 0x0010_0000;

#[derive(Clone, Debug, Default)]
pub struct WorkerOptions {
    /// Dev mode: no supervisor, log to stderr.
    pub foreground: bool,
    /// Inherited GuardianBlock mapping handle (from the supervisor).
    pub guardian: Option<usize>,
    pub supervisor_pid: Option<u32>,
    pub config_dir: Option<PathBuf>,
    /// Test-only (sandbox end-to-end tests): treat the e2e driver's tagged `SendInput` as physical
    /// input and run the engine Active without a reboot. Only the `e2e`-feature build of
    /// `samehandsd` can set this (through `--e2e-input`); a shipping daemon always leaves it false,
    /// so every code path below that reads it is dormant and the behaviour is unchanged. See the
    /// comment on [`samehands_core::marker::E2E_TAG`] for why this must never ship.
    pub e2e_input: bool,
}

/// What the config thread reports to the tray after each compile.
#[derive(Clone, Debug)]
pub struct ConfigReport {
    pub generation: u32,
    pub errors: usize,
    pub warnings: usize,
    pub first_error: Option<String>,
    pub lines: Vec<String>,
    pub gate: Gate,
    /// The keyboard map's state in words.
    pub map: &'static str,
    pub root: PathBuf,
    pub used_last_good: Vec<String>,
    pub kbm_active: bool,
    pub kbm_forced_active: bool,
    pub desired_map_hex: String,
    /// Whose shortcuts the user is used to.
    pub habits: Convention,
}

pub enum ConfigReq {
    Reload,
    Quit,
}

/// Name of the event `samehands` sets to stop a running daemon.
pub fn shutdown_event_name() -> String {
    format!("Local\\samehandsd-shutdown-{}", crate::util::user_name())
}

pub fn open_shutdown_event() -> OwnedHandle {
    crate::util::create_named_event(&shutdown_event_name())
}

/// Keys arrive (`raw`: how many Raw Input counted) but none reaches the hook, and it is not the
/// settings app taking them for a new shortcut. Hooking again then would run a shortcut the user
/// only wants to record.
fn hook_starved(raw: u64, no_callbacks: bool, recording: impl Fn() -> bool) -> bool {
    raw >= 2 && no_callbacks && !recording()
}

fn process_setup() {
    // SAFETY: process-wide loader and priority settings for our own process.
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
        SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
        let state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED
                | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
            StateMask: 0,
        };
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const _ as *const _,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

fn compile_report(
    root: &ConfigRoot,
    generation: u32,
    last_good: &mut LastGood,
    e2e_input: bool,
) -> (Arc<EngineConfig>, ConfigReport) {
    let status = scancode_map::status();
    let advisory = coexist::advisory();
    let probe_facts = if e2e_input {
        // TEST-ONLY (sandbox e2e): assume the generated map is active (like `--assume-map active`)
        // so the engine gate is Active without writing the registry or rebooting. A first pass with
        // default facts yields the desired map, which the real facts then stand in for.
        let probe = configio::load_and_compile(root, &Default::default(), &advisory, generation, false, None);
        scancode_map::host_facts(Some(scancode_map::Assume::Active), Some(&probe.output.keyboard.desired_map))
    } else {
        scancode_map::host_facts(None, None)
    };
    let loaded =
        configio::load_and_compile(root, &probe_facts, &advisory, generation, false, Some(last_good));
    let out = &loaded.output;
    let diags: Vec<&samehands_config::Diag> = loaded.all_diags().collect();
    let errors = diags.iter().filter(|d| d.is_error()).count();
    let warnings = diags.iter().filter(|d| d.severity == samehands_config::Severity::Warning).count();
    let first_error = loaded
        .first_config_error()
        .map(|d| format!("{}:{}:{} {} {}", d.file, d.line, d.col, d.code, d.message));
    let lines = diags.iter().take(12).map(|d| d.to_string()).collect();
    let cfg = Arc::clone(&out.config);
    let report = ConfigReport {
        generation,
        errors,
        warnings,
        first_error,
        lines,
        gate: cfg.below_hook.gate,
        map: status.describe(),
        root: root.path.clone(),
        used_last_good: loaded.used_last_good.clone(),
        kbm_active: advisory.kbm_enabled_with_rows,
        kbm_forced_active: cfg.engine.powertoys_kbm_active,
        desired_map_hex: out.keyboard.desired_map.to_hex(),
        habits: out.habits,
    };
    (cfg, report)
}

/// T5: poll the config files (about 500 ms), recompile on change or request, publish.
#[allow(clippy::too_many_arguments)]
fn spawn_config_thread(
    shared: Arc<Shared>,
    root: ConfigRoot,
    holder: Arc<Mutex<Arc<EngineConfig>>>,
    ctx_tid: u32,
    ui: SyncSender<UiEvent>,
    req: Receiver<ConfigReq>,
    mut last_good: LastGood,
    first_generation: u32,
    e2e_input: bool,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("ku-config".into())
        .spawn(move || {
            let files = configio::files(&root);
            let mut fp = configio::fingerprint(&files);
            let mut generation = first_generation;
            let mut map_fp = map_fingerprint();
            let (mut kbm, mut polls) = (coexist::powertoys_kbm_active(), 0u32);
            loop {
                let mut force = false;
                match req.recv_timeout(std::time::Duration::from_millis(500)) {
                    Ok(ConfigReq::Reload) => force = true,
                    Ok(ConfigReq::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                if shared.shutdown.load(Ordering::Acquire) {
                    break;
                }
                let new_fp = configio::fingerprint(&files);
                let new_map = map_fingerprint();
                // Every 2 s: PowerToys Keyboard Manager turned on or off decides Shadow mode.
                polls = polls.wrapping_add(1);
                if polls.is_multiple_of(4) {
                    let now = coexist::powertoys_kbm_active();
                    force |= now != kbm;
                    kbm = now;
                }
                if !force && new_fp == fp && new_map == map_fp {
                    continue;
                }
                // Debounce editors that save in several steps.
                std::thread::sleep(std::time::Duration::from_millis(150));
                fp = configio::fingerprint(&files);
                map_fp = new_map;
                generation += 1;
                let (cfg, report) = compile_report(&root, generation, &mut last_good, e2e_input);
                log_info!(
                    "config generation {} compiled: {} error(s), {} warning(s)",
                    generation,
                    report.errors,
                    report.warnings
                );
                if let Ok(mut h) = holder.lock() {
                    *h = Arc::clone(&cfg);
                }
                shared.send(HookCmd::Control(Control::SetConfig(cfg)));
                if ctx_tid != 0 {
                    // SAFETY: posting to the context thread.
                    unsafe {
                        windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                            ctx_tid,
                            crate::context::WM_CTX_RESOLVE,
                            0,
                            0,
                        )
                    };
                }
                let _ = ui.try_send(UiEvent::Config(Box::new(report)));
            }
        })
        .expect("spawn config thread")
}

/// Registry value + journal + demotion record, so a map change or demotion triggers a recompile.
fn map_fingerprint() -> u64 {
    let s = scancode_map::status();
    let mut h: u64 = s.state as u64;
    if let Some(raw) = &s.registry_raw {
        for b in raw {
            h = h.wrapping_mul(31).wrapping_add(*b as u64);
        }
    }
    h.wrapping_mul(31).wrapping_add(s.demoted_this_boot as u64)
}

struct App {
    hwnd: HWND,
    shared: Arc<Shared>,
    ui_rx: Receiver<UiEvent>,
    cfg_req: Sender<ConfigReq>,
    tray: Tray,
    settings: SettingsWindow,
    taskbar_created: u32,
    mode: RunMode,
    user_paused: bool,
    pause_until: Option<u64>,
    context: String,
    report: Option<ConfigReport>,
    shown: std::collections::HashSet<String>,
    last_raw: u64,
    last_hook: u64,
    last_check_ms: u64,
    /// The hook thread, by its answers to the pings.
    hook_silence: Silence,
    shutdown_evt: OwnedHandle,
    supervisor: Option<OwnedHandle>,
    guardian: Option<Arc<Guardian>>,
    quitting: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Whether the user paused the engine, as far as its mode tells (`None`: it is off for other reasons).
fn paused_by_user(m: RunMode) -> Option<bool> {
    match m {
        RunMode::Active | RunMode::Shadow => Some(false),
        RunMode::Paused(r) => (r & pause::USER != 0).then_some(true),
    }
}

/// What the tray icon says under the mouse.
fn tooltip(mode: &str, report: Option<&ConfigReport>) -> String {
    let mut t = format!("Same Hands · {mode}");
    if let Some(r) = report {
        t.push_str(if r.habits == Convention::Win { " · Windows shortcuts" } else { " · Mac shortcuts" });
        if r.errors > 0 && r.first_error.is_some() {
            t.push_str(" · config error");
        }
    }
    t
}

impl App {
    fn icon_state(&self) -> (IconState, Badge) {
        let badge = match &self.report {
            Some(r) if r.first_error.is_some() => Badge::Error,
            Some(r) if r.kbm_active && !r.kbm_forced_active => Badge::Warning,
            _ => Badge::None,
        };
        let state = match self.mode {
            RunMode::Active => IconState::Active,
            RunMode::Shadow => IconState::Shadow,
            RunMode::Paused(r) if r & (pause::RESTART_REQUIRED | pause::BELOW_HOOK_OFF) != 0 => {
                IconState::Inactive
            }
            RunMode::Paused(_) => IconState::Paused,
        };
        (state, badge)
    }

    fn mode_text(&self) -> String {
        match self.mode {
            RunMode::Active => "Active".into(),
            RunMode::Shadow => "Shadow (PowerToys Keyboard Manager is on)".into(),
            RunMode::Paused(r) if r & pause::RESTART_REQUIRED != 0 => "Inactive: Restart required".into(),
            RunMode::Paused(r) if r & pause::BELOW_HOOK_OFF != 0 => "Inactive: below_hook = \"off\"".into(),
            RunMode::Paused(_) => "Paused".into(),
        }
    }

    fn refresh(&mut self) {
        let (s, b) = self.icon_state();
        let tip = tooltip(&self.mode_text(), self.report.as_ref());
        self.tray.show(s, b, &tip);
        let mode = match s {
            IconState::Active => Mode::Active,
            IconState::Shadow => Mode::Shadow,
            IconState::Paused => Mode::Paused,
            IconState::Inactive => Mode::Inactive,
        };
        engine_state::publish(self.hwnd, mode);
    }

    fn open_settings(&mut self) {
        if let Err(e) = self.settings.open() {
            log_warn!("the settings window did not open: {e}");
            self.tray.balloon("The Same Hands window did not open", &e, true);
        }
    }

    fn once(&mut self, key: &str, title: &str, text: &str, warning: bool) {
        if self.shown.insert(key.to_string()) {
            self.tray.balloon(title, text, warning);
        }
    }

    fn set_mode(&mut self, m: RunMode) {
        self.shared.send(HookCmd::Control(Control::SetRunMode(m)));
    }

    fn resume_mode(&self) -> RunMode {
        match &self.report {
            Some(r) if r.kbm_active && !r.kbm_forced_active => RunMode::Shadow,
            _ => RunMode::Active,
        }
    }

    fn toggle_pause(&mut self) {
        self.pause_until = None;
        if self.user_paused {
            self.user_paused = false;
            let m = self.resume_mode();
            self.set_mode(m);
        } else {
            self.user_paused = true;
            self.set_mode(RunMode::Paused(pause::USER));
        }
    }

    fn handle_ui(&mut self, ev: UiEvent) {
        match ev {
            UiEvent::Engine(e) => match e {
                EngineEvent::ModeChanged(_) => {} // read from Shared::run_mode every tick

                EngineEvent::PanicReset => {
                    log_info!("panic chord: keyboard reset");
                    self.tray.balloon(
                        "Same Hands",
                        "Keyboard reset. Press the panic chord again within 3 s to pause.",
                        false,
                    );
                }
                EngineEvent::BelowHookDemoted { scan } => {
                    log_warn!(
                        "below-hook map not active (hardware scan {scan:#06x}): demoted to pass-through"
                    );
                    scancode_map::record_demotion(scan);
                    let _ = self.cfg_req.send(ConfigReq::Reload);
                    self.tray.balloon(
                        "Same Hands",
                        "The keyboard map is not active. Use Restart (not Shut down) to turn Same Hands on.",
                        true,
                    );
                }
                EngineEvent::ConfigApplied { generation } => {
                    log_info!("config generation {generation} applied")
                }
                EngineEvent::UnmappedChord { roles } => {
                    log_info!("unmapped chord swallowed: {roles:?}+<key>")
                }
                EngineEvent::Overflow => log_warn!("output overflow: hard release"),
            },
            UiEvent::Notice(n) => {
                let key = format!("notice:{n}");
                self.once(&key, "Same Hands", &n, false);
            }
            UiEvent::Op(op) => match op {
                SameHandsOp::PauseToggle => self.toggle_pause(),
                SameHandsOp::Reload => {
                    let _ = self.cfg_req.send(ConfigReq::Reload);
                }
                SameHandsOp::ResetKeyboard => self.shared.send(HookCmd::Rehook),
                SameHandsOp::ShowStatus => show_status_later(self.hwnd),
            },
            UiEvent::Context { label } => self.context = label,
            UiEvent::Config(r) => {
                let had_errors = self.report.as_ref().is_some_and(|x| x.first_error.is_some());
                if let Some(e) = &r.first_error {
                    log_warn!("config error: {e}");
                    if !had_errors {
                        self.tray.balloon(
                            "Same Hands: configuration error",
                            "The last good configuration stays active. Run `samehands check` for details.",
                            true,
                        );
                    }
                }
                if r.gate == Gate::RestartRequired {
                    self.once(
                        "restart",
                        "Same Hands is waiting for the keyboard map",
                        "Run `samehands scancode-map apply` (as admin), then Restart (not Shut down). Until then every key passes through unchanged.",
                        true,
                    );
                }
                let shadow = r.kbm_active && !r.kbm_forced_active;
                if shadow {
                    self.once(
                        "kbm",
                        "PowerToys Keyboard Manager is on",
                        "Same Hands runs in Shadow mode (passes every key) until you turn Keyboard Manager off in PowerToys Settings.",
                        true,
                    );
                }
                self.report = Some(*r);
                if !self.user_paused {
                    let want = self.resume_mode();
                    let current_req = match self.mode {
                        RunMode::Shadow => RunMode::Shadow,
                        _ => RunMode::Active,
                    };
                    if want != current_req {
                        self.set_mode(want);
                    }
                }
                self.refresh();
            }
            UiEvent::Log(s) => log_info!("{s}"),
        }
    }

    /// Every 100 ms: drain events; every 250 ms: watchdog, heartbeat.
    fn tick(&mut self) {
        while let Ok(ev) = self.ui_rx.try_recv() {
            self.handle_ui(ev);
        }
        self.settings.tick();
        // The engine's effective mode (gate and demotion included) drives the icon.
        let m = runtime::decode_mode(self.shared.run_mode.load(Ordering::Relaxed));
        if m != self.mode {
            self.mode = m;
            // Both Shift keys + Esc pauses and resumes without the menu.
            if let Some(paused) = paused_by_user(m) {
                self.user_paused = paused;
                if !paused {
                    self.pause_until = None;
                }
            }
            log_info!("run mode: {}", self.mode_text());
            self.refresh();
        }
        let now = now_ms();
        if let Some(t) = self.pause_until
            && now >= t
        {
            self.pause_until = None;
            self.user_paused = false;
            let m = self.resume_mode();
            self.set_mode(m);
        }
        if now.saturating_sub(self.last_check_ms) < CHECK_MS {
            return;
        }
        self.last_check_ms = now;
        if let Some(g) = &self.guardian {
            g.block().heartbeat_ms.store(now, Ordering::Release);
        }
        // Liveness: Raw Input keeps counting but the hook does not -> Windows removed it.
        let raw = self.shared.raw_inputs.load(Ordering::Relaxed);
        let hook = self.shared.hook_callbacks.load(Ordering::Relaxed);
        if self.shared.hook_installed.load(Ordering::Relaxed)
            && !self.shared.unhooked.load(Ordering::Relaxed)
            && hook_starved(
                raw.saturating_sub(self.last_raw),
                hook == self.last_hook,
                crate::capture::in_progress,
            )
        {
            log_warn!("keyboard hook appears removed by Windows: rehooking");
            self.shared.send(HookCmd::Rehook);
        }
        self.last_raw = raw;
        self.last_hook = hook;
        if self.shared.faulted.load(Ordering::Acquire) {
            log_error!("the engine faulted inside the hook: exiting so the supervisor recovers");
            std::process::exit(3);
        }
        // Responsiveness: ping the hook thread.
        let pong = self.shared.last_pong_ms.load(Ordering::Acquire);
        if self.hook_silence.look(pong) >= HOOK_SILENT {
            log_error!("hook thread not responding for 5 s: exiting so the supervisor recovers");
            std::process::exit(3);
        }
        self.shared.send(HookCmd::Ping(now));
        // Stop requests.
        let stop_requested = self.shutdown_evt.is_valid() && {
            // SAFETY: valid event handle; zero timeout.
            unsafe { WaitForSingleObject(self.shutdown_evt.0, 0) == WAIT_OBJECT_0 }
        };
        if stop_requested {
            log_info!("shutdown requested");
            self.quit();
        }
        if let Some(s) = &self.supervisor {
            // SAFETY: valid process handle; zero timeout.
            if unsafe { WaitForSingleObject(s.0, 0) } == WAIT_OBJECT_0 {
                log_warn!("supervisor exited: shutting down");
                self.quit();
            }
        }
    }

    fn quit(&mut self) {
        if self.quitting {
            return;
        }
        self.quitting = true;
        self.tray.remove();
        // SAFETY: ends this thread's message loop.
        unsafe { PostQuitMessage(0) };
    }

    fn status_text(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("Mode: {}\n", self.mode_text()));
        s.push_str(&format!("Foreground context: {}\n", self.context));
        if let Some(r) = &self.report {
            s.push_str(&format!("Keyboard map: {} (wanted: {})\n", r.map, r.desired_map_hex));
            s.push_str(&format!("Config folder: {}\n", r.root.display()));
            s.push_str(&format!("Diagnostics: {} error(s), {} warning(s)\n", r.errors, r.warnings));
            if !r.used_last_good.is_empty() {
                s.push_str(&format!("Using last-good copies of: {}\n", r.used_last_good.join(", ")));
            }
            for l in r.lines.iter().take(8) {
                s.push_str(&format!("  {l}\n"));
            }
        }
        let sh = &self.shared;
        s.push_str(&format!(
            "\nHook installed: {} · lost echoes: {} · overflows: {}\n",
            sh.hook_installed.load(Ordering::Relaxed),
            sh.lost_echoes.load(Ordering::Relaxed),
            sh.overflows.load(Ordering::Relaxed)
        ));
        s.push_str("\nPanic chord: both Shift keys + Esc (press again within 3 s to pause).\n");
        s.push_str("Run `samehands check` and `samehands explain <chord>` for details.");
        s
    }
}

const ID_PAUSE: u32 = 10;
const ID_PAUSE15: u32 = 11;
const ID_RESET: u32 = 12;
const ID_RELOAD: u32 = 13;
const ID_STATUS: u32 = 14;
const ID_QUIT: u32 = 15;
const ID_OPEN: u32 = 16;
const WM_SHOW_STATUS: u32 = WM_APP + 2;

fn show_status_later(hwnd: HWND) {
    // SAFETY: posting to our own window.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd, WM_SHOW_STATUS, 0, 0) };
}

fn show_menu(hwnd: HWND) {
    let items = APP.with(|a| {
        let a = a.borrow();
        let a = a.as_ref()?;
        Some(vec![
            MenuItem::Text(1, format!("Same Hands — {}", a.mode_text()), false),
            MenuItem::Text(2, format!("Context: {}", a.context), false),
            MenuItem::Separator,
            MenuItem::Text(ID_OPEN, "Open Same Hands".into(), true),
            MenuItem::Separator,
            MenuItem::Text(ID_PAUSE, if a.user_paused { "Resume".into() } else { "Pause".into() }, true),
            MenuItem::Text(ID_PAUSE15, "Pause for 15 minutes".into(), !a.user_paused),
            MenuItem::Text(ID_RESET, "Reset keyboard".into(), true),
            MenuItem::Text(ID_RELOAD, "Reload configuration".into(), true),
            MenuItem::Text(ID_STATUS, "Show status…".into(), true),
            MenuItem::Separator,
            MenuItem::Text(ID_QUIT, "Quit Same Hands".into(), true),
        ])
    });
    let Some(items) = items else { return };
    let cmd = tray::popup(hwnd, &items);
    APP.with(|a| {
        let mut a = a.borrow_mut();
        let Some(app) = a.as_mut() else { return };
        match cmd {
            ID_OPEN => app.open_settings(),
            ID_PAUSE => app.toggle_pause(),
            ID_PAUSE15 => {
                app.user_paused = true;
                app.pause_until = Some(now_ms() + 15 * 60 * 1000);
                app.set_mode(RunMode::Paused(pause::USER));
            }
            ID_RESET => app.shared.send(HookCmd::Rehook),
            ID_RELOAD => {
                let _ = app.cfg_req.send(ConfigReq::Reload);
            }
            ID_STATUS => show_status_later(hwnd),
            ID_QUIT => {
                log_info!("quit from the tray");
                app.quit();
            }
            _ => {}
        }
    });
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let r = std::panic::catch_unwind(|| handle_msg(hwnd, msg, wparam, lparam));
    match r {
        Ok(Some(v)) => v,
        // SAFETY: default processing for everything we do not handle.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn handle_msg(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_TIMER => {
            with_app(|a| a.tick());
            Some(0)
        }
        WM_TRAY => {
            match tray::click((lparam as u32) & 0xFFFF) {
                Some(Click::Open) => {
                    with_app(App::open_settings);
                }
                Some(Click::Menu) => show_menu(hwnd),
                None => {}
            }
            Some(0)
        }
        WM_SHOW_STATUS => {
            let text = with_app(|a| a.status_text()).unwrap_or_default();
            let t = wide(&text);
            let c = wide("Same Hands status");
            // SAFETY: valid strings; modal box owned by our window.
            unsafe {
                MessageBoxW(hwnd, t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND)
            };
            Some(0)
        }
        WM_WTSSESSION_CHANGE => {
            // 1/3 connect, 2/4 disconnect, 7 lock, 8 unlock.
            with_app(|a| match wparam {
                2 | 4 | 7 => a.shared.send(HookCmd::Control(Control::HardRelease)),
                1 | 3 | 8 => a.shared.send(HookCmd::Rehook),
                _ => {}
            });
            Some(0)
        }
        WM_POWERBROADCAST => {
            with_app(|a| match wparam {
                4 => a.shared.send(HookCmd::Control(Control::HardRelease)), // PBT_APMSUSPEND
                7 | 0x12 => a.shared.send(HookCmd::Rehook),                 // resume
                _ => {}
            });
            Some(1)
        }
        WM_QUERYENDSESSION => Some(1),
        WM_ENDSESSION => {
            if wparam != 0 {
                with_app(|a| {
                    a.shared.send(HookCmd::Control(Control::HardRelease));
                    a.quit();
                });
            }
            Some(0)
        }
        WM_INPUT => {
            // SAFETY: plain header query for the raw input handle in lparam.
            let mut hdr: RAWINPUTHEADER = unsafe { std::mem::zeroed() };
            let mut size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
            // SAFETY: buffer of `size` bytes for the header.
            let n = unsafe {
                GetRawInputData(
                    lparam as HRAWINPUT,
                    RID_HEADER,
                    &mut hdr as *mut _ as *mut _,
                    &mut size,
                    std::mem::size_of::<RAWINPUTHEADER>() as u32,
                )
            };
            if n != u32::MAX && hdr.dwType == RIM_TYPEKEYBOARD && !hdr.hDevice.is_null() {
                with_app(|a| a.shared.raw_inputs.fetch_add(1, Ordering::Relaxed));
            }
            None
        }
        WM_INPUT_DEVICE_CHANGE => {
            if wparam == 2 {
                // GIDC_REMOVAL: hard release only while something is held (G HUB re-enumerates).
                with_app(|a| {
                    if a.shared.engine_busy.load(Ordering::Relaxed) {
                        a.shared.send(HookCmd::Control(Control::HardRelease));
                    }
                });
            }
            Some(0)
        }
        m => {
            let tc = with_app(|a| a.taskbar_created).unwrap_or(0);
            if tc != 0 && m == tc {
                with_app(|a| {
                    let (s, b) = a.icon_state();
                    a.tray.readd(s, b);
                });
                return Some(0);
            }
            None
        }
    }
}

fn create_window() -> Result<HWND, String> {
    let class = wide(engine_state::CLASS);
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
    // SAFETY: valid class description; the class name outlives the call.
    unsafe { RegisterClassW(&wc) };
    let title = wide("Same Hands");
    // SAFETY: a hidden top-level window (not message-only: it must receive broadcasts).
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err(format!("creating the main window failed (error {})", crate::util::last_error()));
    }
    Ok(hwnd)
}

/// Run the worker until Quit / shutdown. Returns the process exit code.
pub fn run_worker(opts: WorkerOptions) -> i32 {
    if opts.foreground {
        // A GUI-subsystem build has no console: borrow the parent's for dev-mode logs.
        // SAFETY: attaching to the parent's console, if any; failure is harmless.
        unsafe { windows_sys::Win32::System::Console::AttachConsole(u32::MAX) };
    }
    process_setup();
    crate::logging::init("samehandsd", opts.foreground);
    log_info!(
        "samehandsd {} starting (elevated: {}, foreground: {})",
        samehands_core::VERSION,
        crate::util::is_elevated(),
        opts.foreground
    );
    if opts.e2e_input {
        log_warn!(
            "E2E INPUT MODE: this worker treats the e2e driver's tagged injections as physical keys \
             and runs the engine Active without the Scancode Map. TEST BUILD ONLY; never install it."
        );
    }
    let guardian = opts.guardian.and_then(Guardian::open).map(Arc::new);
    if let Some(g) = &guardian {
        g.block().worker_pid.store(std::process::id(), Ordering::Release);
        g.block().state.store(1, Ordering::Release);
    }
    let shared = Shared::new(guardian.clone(), opts.e2e_input);
    let root = crate::paths::config_root(opts.config_dir.clone());
    let mut last_good =
        LastGood::new(crate::util::is_elevated().then(|| crate::paths::state_dir().join("last-good")));
    let (cfg, report) = compile_report(&root, 1, &mut last_good, opts.e2e_input);
    log_info!(
        "config root {} ({}); {} error(s); gate {:?}; map {}",
        root.path.display(),
        root.chosen_by,
        report.errors,
        report.gate,
        report.map
    );

    let (ui_tx, ui_rx) = sync_channel::<UiEvent>(1024);
    let (act_tx, act_rx) = channel();
    let (cfg_tx, cfg_rx) = channel();
    let (producer, consumer) = runtime::new_ring();
    let inj = runtime::spawn_injector(Arc::clone(&shared), consumer, act_tx, ui_tx.clone());
    let actions = crate::actions::spawn_action_thread(act_rx, Arc::clone(&shared), ui_tx.clone());
    let hook =
        match runtime::spawn_hook_thread(Arc::clone(&shared), Arc::clone(&cfg), producer, ui_tx.clone()) {
            Ok(h) => h,
            Err(e) => {
                log_error!("{e}");
                return 2;
            }
        };
    let holder = Arc::new(Mutex::new(Arc::clone(&cfg)));
    let (ctx, ctx_tid) =
        crate::context::spawn_context_thread(Arc::clone(&shared), Arc::clone(&holder), ui_tx.clone());
    let config = spawn_config_thread(
        Arc::clone(&shared),
        root.clone(),
        holder,
        ctx_tid,
        ui_tx.clone(),
        cfg_rx,
        last_good,
        1,
        opts.e2e_input,
    );

    let hwnd = match create_window() {
        Ok(h) => h,
        Err(e) => {
            log_error!("{e}");
            return 2;
        }
    };
    // SAFETY: valid window; registrations for notifications this window handles.
    unsafe {
        WTSRegisterSessionNotification(hwnd, 0);
        let rid = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 6,
            dwFlags: RIDEV_INPUTSINK | RIDEV_DEVNOTIFY,
            hwndTarget: hwnd,
        };
        RegisterRawInputDevices(&rid, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32);
        // The elevated tray must accept Explorer's (Medium IL) callback messages.
        ChangeWindowMessageFilterEx(hwnd, WM_TRAY, MSGFLT_ALLOW, std::ptr::null_mut());
        SetTimer(hwnd, TIMER_TICK, 100, None);
    }
    let tc_name = wide("TaskbarCreated");
    // SAFETY: valid string.
    let taskbar_created = unsafe { RegisterWindowMessageW(tc_name.as_ptr()) };
    // SAFETY: allow the broadcast through UIPI as well.
    unsafe { ChangeWindowMessageFilterEx(hwnd, taskbar_created, MSGFLT_ALLOW, std::ptr::null_mut()) };
    let supervisor = opts.supervisor_pid.map(|pid| {
        // SAFETY: SYNCHRONIZE right on the parent; closed on drop.
        OwnedHandle(unsafe { OpenProcess(SYNCHRONIZE, 0, pid) })
    });
    let app = App {
        hwnd,
        shared: Arc::clone(&shared),
        ui_rx,
        cfg_req: cfg_tx.clone(),
        tray: Tray::new(hwnd, WM_TRAY),
        settings: SettingsWindow::new(opts.config_dir.clone()),
        taskbar_created,
        mode: runtime::decode_mode(shared.run_mode.load(Ordering::Relaxed)),
        user_paused: false,
        pause_until: None,
        context: "global".into(),
        report: None,
        shown: Default::default(),
        last_raw: 0,
        last_hook: 0,
        last_check_ms: 0,
        hook_silence: Silence::default(),
        shutdown_evt: {
            let e = open_shutdown_event();
            if opts.foreground {
                // Dev mode has no supervisor to clear a stop left over from an earlier run.
                // SAFETY: valid event handle.
                unsafe { windows_sys::Win32::System::Threading::ResetEvent(e.0) };
            }
            e
        },
        supervisor,
        guardian: guardian.clone(),
        quitting: false,
    };
    APP.with(|a| *a.borrow_mut() = Some(app));
    // Initial state: the report decides Shadow vs Active and shows the first notices.
    let _ = ui_tx.try_send(UiEvent::Config(Box::new(report)));
    with_app(|a| a.refresh());

    // SAFETY: MSG is plain data.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        // SAFETY: valid MSG buffer; all messages of this thread.
        let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
        if r == 0 || r == -1 {
            break;
        }
        // SAFETY: standard dispatch.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    // Clean shutdown: hard release, drain, unhook, stop threads.
    log_info!("shutting down");
    shared.send(HookCmd::Shutdown);
    let _ = hook.join();
    shared.shutdown.store(true, Ordering::Release);
    if let Some(t) = shared.injector.get() {
        t.unpark();
    }
    let _ = inj.join();
    let _ = cfg_tx.send(ConfigReq::Quit);
    let _ = config.join();
    if ctx_tid != 0 {
        // SAFETY: posting to the context thread.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                ctx_tid,
                crate::context::WM_CTX_QUIT,
                0,
                0,
            )
        };
    }
    let _ = ctx.join();
    drop(actions);
    if let Some(g) = &guardian {
        g.clear_all();
        g.block().state.store(2, Ordering::Release);
    }
    APP.with(|a| *a.borrow_mut() = None);
    // SAFETY: destroying our window.
    unsafe { DestroyWindow(hwnd) };
    log_info!("stopped");
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hook_is_left_alone_while_a_shortcut_is_recorded() {
        assert!(hook_starved(2, true, || false));
        assert!(!hook_starved(6, true, || true));
        assert!(!hook_starved(1, true, || false));
        assert!(!hook_starved(6, false, || false));
    }

    #[test]
    fn the_tray_icon_says_whose_shortcuts_are_in_use() {
        let dir = std::env::temp_dir().join(format!("samehands-tooltip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root = ConfigRoot { path: dir.clone(), chosen_by: "test", overlay: None };
        let tip = |file: &str| {
            std::fs::write(dir.join("samehands.toml"), file).unwrap();
            let (_, report) = compile_report(&root, 1, &mut LastGood::default(), false);
            tooltip("Active", Some(&report))
        };
        let tips = [
            tip("version = 1\n"),
            tip("version = 1\n[profile]\nshortcuts = \"windows\"\n"),
            tip("version = 1\n[bind]\n\"cmd+x\" = \n"),
        ];
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(tooltip("Active", None), "Same Hands · Active");
        assert_eq!(
            tips,
            [
                "Same Hands · Active · Mac shortcuts",
                "Same Hands · Active · Windows shortcuts",
                "Same Hands · Active · Mac shortcuts · config error"
            ]
        );
    }

    #[test]
    fn the_menu_offers_resume_however_the_pause_was_made() {
        assert_eq!(paused_by_user(RunMode::Paused(pause::USER)), Some(true));
        assert_eq!(paused_by_user(RunMode::Paused(pause::USER | pause::RESTART_REQUIRED)), Some(true));
        assert_eq!(paused_by_user(RunMode::Active), Some(false));
        assert_eq!(paused_by_user(RunMode::Shadow), Some(false));
        assert_eq!(paused_by_user(RunMode::Paused(pause::RESTART_REQUIRED)), None);
    }
}
