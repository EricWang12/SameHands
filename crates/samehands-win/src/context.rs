//! Context thread (T4, design §4.13): foreground WinEvents -> `AppFacts` -> resolver ->
//! `ContextCell` + `Control::FocusChanged`; context mode `off` unhooks (games). For an app with a
//! terminal in it the control with the keyboard counts as well ([`crate::focus`]): it is asked for
//! when the app comes to the front, on every focus event inside it, and when Control or Command
//! goes down.
//!
//! Windows does not tell of every change: its event can come before the change, or not at all. So
//! every key that goes down compares the window in front with the one the rules are for, and while
//! mode `off` lets us see no keys, a timer does.

use crate::focus::{Answer, Front, Question, Reader};
use crate::runtime::{HookCmd, Shared, UiEvent};
use crate::util::{OwnedHandle, from_wide};
use samehands_core::context::{AppFacts, ContextView};
use samehands_core::keymap::ContextMode;
use samehands_core::{Control, EngineConfig};
use std::cell::RefCell;
use std::sync::atomic::Ordering;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_OBJECT_FOCUS, EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_FOREGROUND, GetClassNameW,
    GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, KillTimer, MSG, PM_NOREMOVE, PeekMessageW,
    SetTimer, TranslateMessage, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_TIMER, WM_USER,
};

/// Ask T4 to re-resolve the foreground (after a config swap).
pub const WM_CTX_RESOLVE: u32 = WM_APP + 0x20;
pub const WM_CTX_QUIT: u32 = WM_APP + 0x21;
/// Ask the app in front which of its controls has the keyboard.
pub const WM_CTX_ASK: u32 = WM_APP + 0x22;
/// It answered.
const WM_CTX_ANSWER: u32 = WM_APP + 0x23;
/// Another window is in front than the one the rules are for, and no event said so.
pub const WM_CTX_MISSED: u32 = WM_APP + 0x24;
/// How often to look at the window in front while no key can tell.
const LOOK_MS: u32 = 1000;

struct CtxState {
    shared: Arc<Shared>,
    cfg: Arc<Mutex<Arc<EngineConfig>>>,
    ui: SyncSender<UiEvent>,
    last_label: String,
    last_mode: ContextMode,
    front: Front,
    /// Runs in mode `off`; else 0.
    timer: usize,
    /// The app in front, while its controls count: a hook for its focus events, and what to ask.
    asked: Option<(HWINEVENTHOOK, Question)>,
    /// Started with the first such app.
    reader: Option<Reader>,
}

thread_local! {
    static CTX: RefCell<Option<CtxState>> = const { RefCell::new(None) };
}

pub(crate) fn app_facts(hwnd: HWND) -> AppFacts {
    let mut f = AppFacts::default();
    if hwnd.is_null() {
        return f;
    }
    let mut pid = 0u32;
    // SAFETY: valid out pointer; hwnd may be stale, which only yields 0.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    let mut class = [0u16; 256];
    // SAFETY: buffer length passed.
    let n = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    if n > 0 {
        f.window_class = from_wide(&class[..n as usize]);
    }
    if pid != 0 {
        // SAFETY: limited query right works across integrity levels; handle closed on drop.
        let h = OwnedHandle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) });
        if h.is_valid() {
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            // SAFETY: buffer and its length.
            if unsafe { QueryFullProcessImageNameW(h.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) } != 0
            {
                let path = from_wide(&buf[..len as usize]);
                f.exe_name = path.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
                f.exe_path = path.to_ascii_lowercase().replace('\\', "/");
            }
        }
    }
    f
}

fn with_state(f: impl FnOnce(&mut CtxState)) {
    CTX.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            f(st);
        }
    });
}

impl CtxState {
    fn new(shared: Arc<Shared>, cfg: Arc<Mutex<Arc<EngineConfig>>>, ui: SyncSender<UiEvent>) -> CtxState {
        CtxState {
            shared,
            cfg,
            ui,
            last_label: String::new(),
            last_mode: ContextMode::Active,
            front: Front::default(),
            timer: 0,
            asked: None,
            reader: None,
        }
    }

    fn config(&self) -> Option<Arc<EngineConfig>> {
        self.cfg.lock().ok().map(|c| Arc::clone(&c))
    }

    fn resolve_foreground(&mut self) {
        // SAFETY: no preconditions.
        self.resolve(unsafe { GetForegroundWindow() }, true);
    }

    /// Catch up with a change that no event told of. The keys that are down stay down: they may be
    /// for the new window.
    fn catch_up(&mut self) {
        // SAFETY: no preconditions.
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd as isize != self.shared.front.load(Ordering::Relaxed) {
            self.resolve(hwnd, false);
        }
    }

    fn resolve(&mut self, hwnd: HWND, moved: bool) {
        self.shared.front.store(hwnd as isize, Ordering::Relaxed);
        let facts = app_facts(hwnd);
        // Foreground keyboard layout for the injector's VK -> scan translation.
        let mut pid = 0u32;
        // SAFETY: valid out pointer.
        let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        // SAFETY: plain query.
        let hkl = unsafe { GetKeyboardLayout(tid) };
        self.shared.hkl.store(hkl as usize, Ordering::Relaxed);
        let Some(cfg) = self.config() else { return };
        let controls_count = self.front.show(hwnd as isize, facts, &cfg.resolver);
        self.publish(&cfg, moved);
        self.listen(controls_count.then_some(Question { window: hwnd as isize, pid }));
        self.ask();
    }

    /// Put the rules for what is in front into force. `moved`: Windows says that it is another
    /// window, so what is held for the old one is let go; else keys stay down.
    fn publish(&mut self, cfg: &EngineConfig, moved: bool) {
        let (id, mode, flags, label) = cfg.resolver.resolve(&self.front.facts);
        let view = ContextView { id, flags, generation: cfg.generation };
        self.shared.context.store(view.pack(), Ordering::Release);
        if moved {
            self.shared.send(HookCmd::Control(Control::FocusChanged));
        }
        if mode != self.last_mode {
            if mode == ContextMode::Off {
                self.shared.send(HookCmd::SetUnhooked(true));
            } else if self.last_mode == ContextMode::Off {
                self.shared.send(HookCmd::SetUnhooked(false));
            }
            if self.last_mode == ContextMode::Raw && mode != ContextMode::Off {
                // RDP clients install their own hooks: be first again.
                self.shared.send(HookCmd::Rehook);
            }
            self.last_mode = mode;
            self.watch(mode == ContextMode::Off);
        }
        let label = if id == 0 { "global" } else { label };
        if label != self.last_label {
            self.last_label = label.to_string();
            let _ = self.ui.try_send(UiEvent::Context { label: self.last_label.clone() });
        }
    }

    /// Look at the window in front from time to time.
    fn watch(&mut self, on: bool) {
        // SAFETY: a timer of this thread without a callback, stopped once.
        unsafe {
            if on && self.timer == 0 {
                self.timer = SetTimer(std::ptr::null_mut(), 0, LOOK_MS, None);
            } else if !on && self.timer != 0 {
                KillTimer(std::ptr::null_mut(), std::mem::take(&mut self.timer));
            }
        }
    }

    /// Follow the focus inside this app (`None`: its controls do not count).
    fn listen(&mut self, app: Option<Question>) {
        let same = matches!((&self.asked, &app), (Some((_, old)), Some(new)) if old.pid == new.pid);
        let hook = match self.asked.take() {
            Some((hook, _)) if same => hook,
            old => {
                if let Some((hook, _)) = old {
                    unhook(hook);
                }
                app.map_or(std::ptr::null_mut(), |q| event_hook(EVENT_OBJECT_FOCUS, q.pid))
            }
        };
        self.asked = app.map(|q| (hook, q));
        // SAFETY: no preconditions.
        let tid = if app.is_some() { unsafe { GetCurrentThreadId() } } else { 0 };
        self.shared.focus_tid.store(tid, Ordering::Relaxed);
    }

    fn ask(&mut self) {
        let Some((_, q)) = self.asked else { return };
        // SAFETY: no preconditions.
        let start = || Reader::start(unsafe { GetCurrentThreadId() }, WM_CTX_ANSWER);
        self.reader.get_or_insert_with(start).ask(q);
    }

    fn hear(&mut self) {
        let answers: Vec<Answer> = self.reader.iter().flat_map(|r| r.answers.try_iter()).collect();
        self.learn(answers);
    }

    fn learn(&mut self, answers: Vec<Answer>) {
        let mut news = false;
        for a in answers {
            news |= self.front.learn(a);
        }
        if news && let Some(cfg) = self.config() {
            self.publish(&cfg, false);
        }
    }
}

/// An out-of-context hook with our callback, delivered through this thread's message loop.
/// `pid` 0: of every process.
fn event_hook(event: u32, pid: u32) -> HWINEVENTHOOK {
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    // SAFETY: a callback for the lifetime of the program, no module for out-of-context hooks.
    unsafe { SetWinEventHook(event, event, std::ptr::null_mut(), Some(win_event_proc), pid, 0, flags) }
}

fn unhook(hook: HWINEVENTHOOK) {
    if !hook.is_null() {
        // SAFETY: our own hook, removed once, on the thread that set it.
        unsafe { UnhookWinEvent(hook) };
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND {
        let _ = std::panic::catch_unwind(|| with_state(CtxState::resolve_foreground));
    } else if event == EVENT_OBJECT_FOCUS {
        let _ = std::panic::catch_unwind(|| with_state(CtxState::ask));
    } else if event == EVENT_SYSTEM_DESKTOPSWITCH {
        // UAC / Ctrl+Alt+Del: no hook runs on the secure desktop; release everything and rehook
        // when we come back (design §4.16).
        CTX.with(|c| {
            if let Ok(g) = c.try_borrow()
                && let Some(st) = g.as_ref()
            {
                st.shared.send(HookCmd::Control(Control::HardRelease));
                st.shared.send(HookCmd::Rehook);
            }
        });
    }
}

/// Start T4; returns its thread id (for `WM_CTX_RESOLVE`).
pub fn spawn_context_thread(
    shared: Arc<Shared>,
    cfg: Arc<Mutex<Arc<EngineConfig>>>,
    ui: SyncSender<UiEvent>,
) -> (std::thread::JoinHandle<()>, u32) {
    let (tx, rx) = std::sync::mpsc::channel();
    let h = std::thread::Builder::new()
        .name("ku-context".into())
        .spawn(move || {
            // SAFETY: MSG is plain data.
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            // SAFETY: creates the message queue.
            unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE) };
            // SAFETY: no preconditions.
            let _ = tx.send(unsafe { GetCurrentThreadId() });
            // SAFETY: no preconditions.
            shared.context_tid.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
            CTX.with(|c| *c.borrow_mut() = Some(CtxState::new(shared, cfg, ui)));
            let hooks = [EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_DESKTOPSWITCH].map(|e| event_hook(e, 0));
            with_state(CtxState::resolve_foreground);
            loop {
                // SAFETY: valid MSG buffer.
                let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
                if r == 0 || r == -1 || msg.message == WM_CTX_QUIT {
                    break;
                }
                let handle: Option<fn(&mut CtxState)> = match msg.message {
                    WM_CTX_RESOLVE => Some(CtxState::resolve_foreground),
                    WM_CTX_ASK => Some(CtxState::ask),
                    WM_CTX_ANSWER => Some(CtxState::hear),
                    WM_CTX_MISSED | WM_TIMER => Some(CtxState::catch_up),
                    _ => None,
                };
                if let Some(handle) = handle {
                    with_state(handle);
                    continue;
                }
                // SAFETY: standard dispatch.
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            with_state(|st| {
                st.watch(false);
                st.listen(None);
            });
            hooks.into_iter().for_each(unhook);
        })
        .expect("spawn context thread");
    let tid = rx.recv().unwrap_or(0);
    (h, tid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stay_down_when_the_focus_moves_inside_a_window() {
        let (facts, coexist) = Default::default();
        let cfg =
            samehands_config::compile(&samehands_config::builtin::sources(), &facts, &coexist, 1, false);
        let (shared, (ui, told)) = (Shared::new(None, false), std::sync::mpsc::sync_channel(8));
        let mut t4 = CtxState::new(Arc::clone(&shared), Arc::new(Mutex::new(Arc::clone(&cfg.config))), ui);
        // What reached the hook thread, the engine and the tray since the last look.
        let seen = || {
            let let_go = shared.cmds.lock().unwrap().drain(..).count();
            let rules = ContextView::unpack(shared.context.load(Ordering::Acquire)).id;
            let labels = told.try_iter().map(|e| match e {
                UiEvent::Context { label } => label,
                _ => "?".into(),
            });
            (let_go, rules != 0, labels.collect::<Vec<_>>().join(" "))
        };

        let cursor = AppFacts { exe_name: "cursor.exe".into(), ..Default::default() };
        t4.front.show(2, cursor, &cfg.config.resolver);
        t4.publish(&cfg.config, true);
        assert_eq!(seen(), (1, false, "global".into()));

        let focus = |class: &str| vec![Answer { window: 2, class: class.into() }];
        t4.learn(focus("xterm-helper-textarea"));
        assert_eq!(seen(), (0, true, "cursor-terminal".into()));
        t4.learn(focus("xterm-helper-textarea"));
        assert_eq!(seen(), (0, true, "".into()));
        t4.learn(focus("inputarea"));
        assert_eq!(seen(), (0, false, "global".into()));
    }
}
