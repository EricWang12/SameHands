//! The hook thread (T1) and the injector thread (T2), design §4.2–§4.4 and §4.12.
//!
//! T1 owns the engine. The low-level hook callback copies the event, normalizes it, steps the
//! engine, applies the echo barrier and pushes injections into a wait-free SPSC ring; it never
//! injects, allocates on the hot path, locks or does IO. T2 drains the ring with `SendInput`
//! (VK + scan + EXTENDEDKEY and our marker) and is the single writer of the slot ledger.

use crate::guardian::Guardian;
use crate::util::now_ms;
use samehands_core::binding::{Call, Script, ScriptEvent};
use samehands_core::config::KeyboardProfile;
use samehands_core::context::ContextView;
use samehands_core::marker::{Marker, flags as mflags, is_e2e_tag};
use samehands_core::normalize::{KbdRaw, KeyInput, Normalized, llkhf, normalize};
use samehands_core::{
    Control, Engine, EngineConfig, EngineEvent, Key, KeyClass, KeySet, OutBuf, OutOp, Role, RunMode,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    THREAD_PRIORITY_TIME_CRITICAL,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC_EX, MapVirtualKeyExW, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT,
    KillTimer, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_APP, WM_TIMER, WM_USER,
};

/// Wakes T1's message loop to drain commands.
pub const WM_HOOK_CMD: u32 = WM_APP + 0x10;
const RING_CAP: usize = 4096;

/// Commands to the hook thread (drained between callbacks).
pub enum HookCmd {
    Control(Control),
    /// Install a new hook, then remove the old one; hard release.
    Rehook,
    /// Context mode `off` (games): hard release and unhook; false = rehook.
    SetUnhooked(bool),
    Ping(u64),
    Shutdown,
}

/// Events for the main (tray) thread.
pub enum UiEvent {
    Engine(EngineEvent),
    Notice(Arc<str>),
    Op(samehands_core::binding::SameHandsOp),
    Context { label: String },
    Config(Box<crate::worker::ConfigReport>),
    Log(String),
}

/// One injector op.
pub enum InjOp {
    Key {
        key: Key,
        up: bool,
        seq: u32,
    },
    /// A physical event re-injected behind pending injections (echo barrier).
    Raw {
        vk: u16,
        scan: u16,
        ext: bool,
        up: bool,
        seq: u32,
    },
    Mask {
        down: u32,
        up: u32,
    },
    Script {
        script: Arc<Script>,
        first_seq: u32,
    },
    Call(Call),
    Notify(Arc<str>),
    LedgerClear(Key),
}

/// State shared across the worker's threads (atomics only on the hook path).
pub struct Shared {
    pub nonce: u8,
    /// Test-only (sandbox e2e): read once per hook event; false in every shipping daemon, so the
    /// e2e branch in [`HookState::on_event`] never runs. See [`samehands_core::marker::E2E_TAG`].
    pub e2e_input: bool,
    pub mask_vk: AtomicU8,
    pub injected_through: AtomicU32,
    pub injected_at_ms: AtomicU64,
    pub hook_callbacks: AtomicU64,
    pub raw_inputs: AtomicU64,
    pub context: AtomicU64,
    /// The window that the rules in `context` are for.
    pub front: AtomicIsize,
    /// T4's thread id, to tell it that another window is in front.
    pub context_tid: AtomicU32,
    /// T4's thread id while the rules depend on which control of the app in front has the keyboard:
    /// it asks again when Control or Command goes down. Else 0.
    pub focus_tid: AtomicU32,
    pub hkl: AtomicUsize,
    pub hook_installed: AtomicBool,
    pub unhooked: AtomicBool,
    pub last_pong_ms: AtomicU64,
    pub hook_tid: AtomicU32,
    /// 0 idle, else the engine holds something (for device-removal handling).
    pub engine_busy: AtomicBool,
    pub shutdown: AtomicBool,
    pub injector: OnceLock<std::thread::Thread>,
    pub cmds: Mutex<VecDeque<HookCmd>>,
    pub guardian: Option<Arc<Guardian>>,
    pub echo_timeout_ms: AtomicU32,
    pub lost_echoes: AtomicU64,
    pub overflows: AtomicU64,
    pub injector_stalls: AtomicU64,
    /// The engine panicked inside the hook: the main thread exits so the supervisor recovers.
    pub faulted: AtomicBool,
    pub max_callback_us: AtomicU64,
    /// The engine's effective run mode, encoded by [`encode_mode`] (read by the tray).
    pub run_mode: AtomicU8,
}

pub fn encode_mode(m: RunMode) -> u8 {
    match m {
        RunMode::Active => 0,
        RunMode::Shadow => 1,
        RunMode::Paused(r) => 2 | (r << 2),
    }
}

pub fn decode_mode(v: u8) -> RunMode {
    match v {
        0 => RunMode::Active,
        1 => RunMode::Shadow,
        v => RunMode::Paused(v >> 2),
    }
}

impl Shared {
    /// Tell T4 if Windows did not say that another window is in front. The new rules are there a
    /// moment later, for the next key.
    fn notice_the_front(&self) {
        // SAFETY: a plain query and a message to a thread id; harmless if the thread is gone.
        unsafe {
            if GetForegroundWindow() as isize != self.front.load(Ordering::Relaxed) {
                let tid = self.context_tid.load(Ordering::Relaxed);
                PostThreadMessageW(tid, crate::context::WM_CTX_MISSED, 0, 0);
            }
        }
    }

    pub fn new(guardian: Option<Arc<Guardian>>, e2e_input: bool) -> Arc<Shared> {
        // Random-ish per-start nonce, never 0.
        let nonce = ((now_ms() ^ (std::process::id() as u64).rotate_left(17)) % 255 + 1) as u8;
        Arc::new(Shared {
            nonce,
            e2e_input,
            mask_vk: AtomicU8::new(0xE8),
            injected_through: AtomicU32::new(0),
            injected_at_ms: AtomicU64::new(0),
            hook_callbacks: AtomicU64::new(0),
            raw_inputs: AtomicU64::new(0),
            context: AtomicU64::new(0),
            front: AtomicIsize::new(0),
            context_tid: AtomicU32::new(0),
            focus_tid: AtomicU32::new(0),
            hkl: AtomicUsize::new(0),
            hook_installed: AtomicBool::new(false),
            unhooked: AtomicBool::new(false),
            last_pong_ms: AtomicU64::new(now_ms()),
            hook_tid: AtomicU32::new(0),
            engine_busy: AtomicBool::new(false),
            shutdown: AtomicBool::new(false),
            injector: OnceLock::new(),
            cmds: Mutex::new(VecDeque::new()),
            guardian,
            echo_timeout_ms: AtomicU32::new(50),
            lost_echoes: AtomicU64::new(0),
            overflows: AtomicU64::new(0),
            injector_stalls: AtomicU64::new(0),
            faulted: AtomicBool::new(false),
            max_callback_us: AtomicU64::new(0),
            run_mode: AtomicU8::new(encode_mode(RunMode::Paused(0))),
        })
    }

    /// Queue a command for the hook thread and wake it.
    pub fn send(&self, cmd: HookCmd) {
        if let Ok(mut q) = self.cmds.lock() {
            q.push_back(cmd);
        }
        let tid = self.hook_tid.load(Ordering::Acquire);
        if tid != 0 {
            // SAFETY: posting a message to a thread id; harmless if the thread is gone.
            unsafe { PostThreadMessageW(tid, WM_HOOK_CMD, 0, 0) };
        }
    }
}

struct HookState {
    engine: Engine,
    out: OutBuf,
    shared: Arc<Shared>,
    producer: rtrb::Producer<InjOp>,
    ui: SyncSender<UiEvent>,
    seq: u32,
    echo_through: u32,
    last_push_ms: u64,
    overflowed: bool,
}

thread_local! {
    static HOOK: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

impl HookState {
    fn next_seq(&mut self) -> u32 {
        loop {
            self.seq = self.seq.wrapping_add(1);
            if self.seq != 0 && !Marker::is_reserved_seq(self.seq) {
                return self.seq;
            }
        }
    }

    fn barrier_clear(&mut self, now: u64) -> bool {
        use crate::barrier::{Verdict, verdict};
        let v = verdict(
            self.seq,
            self.echo_through,
            self.shared.injected_through.load(Ordering::Acquire),
            self.shared.injected_at_ms.load(Ordering::Acquire),
            self.last_push_ms,
            now,
            self.shared.echo_timeout_ms.load(Ordering::Relaxed) as u64,
        );
        match v {
            Verdict::Clear => {}
            Verdict::Pending => return false,
            Verdict::WrittenOff => {
                self.echo_through = self.seq;
                self.shared.lost_echoes.fetch_add(1, Ordering::Relaxed);
            }
            Verdict::Stalled => {
                self.echo_through = self.seq;
                self.shared.injector_stalls.fetch_add(1, Ordering::Relaxed);
            }
        }
        true
    }

    fn push(&mut self, op: InjOp) {
        if self.producer.push(op).is_err() {
            self.overflowed = true;
            self.shared.overflows.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Convert engine ops to injector ops; `Native` becomes a re-injection of `raw` when set.
    fn push_ops(&mut self, ops_len: usize, skip_first: bool, raw: Option<&KbdRaw>) {
        let start = if skip_first { 1 } else { 0 };
        let mut pushed = false;
        for i in start..ops_len {
            let op = self.out.ops()[i].clone();
            match op {
                OutOp::Native => {
                    if let Some(r) = raw {
                        let seq = self.next_seq();
                        self.push(InjOp::Raw {
                            vk: r.vk as u16,
                            scan: (r.scan & 0xFF) as u16,
                            ext: r.flags & llkhf::EXTENDED != 0,
                            up: r.is_up(),
                            seq,
                        });
                        pushed = true;
                    }
                }
                OutOp::Down(k) => {
                    let seq = self.next_seq();
                    self.push(InjOp::Key { key: k, up: false, seq });
                    pushed = true;
                }
                OutOp::Up(k) => {
                    let seq = self.next_seq();
                    self.push(InjOp::Key { key: k, up: true, seq });
                    pushed = true;
                }
                OutOp::Mask => {
                    let down = self.next_seq();
                    let up = self.next_seq();
                    self.push(InjOp::Mask { down, up });
                    pushed = true;
                }
                OutOp::Script(s) => {
                    let n = s.event_count();
                    let first_seq = if n == 0 { self.seq } else { self.next_seq() };
                    for _ in 1..n {
                        let _ = self.next_seq();
                    }
                    self.push(InjOp::Script { script: s, first_seq });
                    pushed = true;
                }
                OutOp::Call(c) => {
                    self.push(InjOp::Call(c));
                    pushed = true;
                }
                OutOp::Notify(n) => self.push(InjOp::Notify(n)),
                OutOp::LedgerClear(k) => self.push(InjOp::LedgerClear(k)),
            }
        }
        if pushed {
            self.last_push_ms = now_ms();
            if let Some(t) = self.shared.injector.get() {
                t.unpark();
            }
        }
    }

    fn drain_events(&mut self) {
        while let Some(e) = self.engine.pop_event() {
            if matches!(e, EngineEvent::PanicReset) {
                // Press 1 of the panic chord: rehook once the callback returns.
                if let Ok(mut q) = self.shared.cmds.lock() {
                    q.push_back(HookCmd::Rehook);
                }
                // SAFETY: posting to our own thread.
                unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_HOOK_CMD, 0, 0) };
            }
            let _ = self.ui.try_send(UiEvent::Engine(e));
        }
        self.shared.engine_busy.store(!self.engine.is_idle(), Ordering::Relaxed);
        self.shared.run_mode.store(encode_mode(self.engine.run_mode()), Ordering::Relaxed);
    }

    /// The hook decision for one raw event. Returns true to swallow it.
    fn on_event(&mut self, raw: &KbdRaw) -> bool {
        // TEST-ONLY (sandbox e2e): the driver injects the keys a real keyboard would deliver under
        // the active Scancode Map, tagged with E2E_TAG, to exercise the real input stack inside a
        // disposable VM. Strip the injected flags so the engine treats the tagged event exactly as
        // physical hardware input (otherwise `normalize` would class it as another tool's injection
        // and pass it through untranslated). `shared.e2e_input` is false in every shipping daemon,
        // so this branch never runs there and the behaviour is byte-for-byte unchanged. This is
        // confined to a test build because an elevated Same Hands that re-injected attacker-chosen
        // "physical" input could reach High-IL windows UIPI is meant to protect.
        let e2e_raw;
        let raw = if self.shared.e2e_input && is_e2e_tag(raw.extra) {
            e2e_raw = KbdRaw { flags: raw.flags & !(llkhf::INJECTED | llkhf::LOWER_IL_INJECTED), ..*raw };
            &e2e_raw
        } else {
            raw
        };
        let cfg = Arc::clone(self.engine.config());
        match normalize(raw, self.shared.nonce, &cfg.below_hook) {
            Normalized::OwnEcho { seq, flags } => {
                if flags & mflags::NOSEQ == 0 {
                    self.echo_through = seq;
                }
                return false;
            }
            Normalized::OtherEcho(input) => {
                if let Some(i) = input {
                    self.engine.on_foreign(i);
                }
                return false;
            }
            Normalized::Phantom => return false,
            Normalized::Foreign(i) => {
                self.engine.on_foreign(i);
                return false;
            }
            Normalized::Impossible { scan, input } => {
                self.engine.on_impossible(input, scan, &mut self.out);
            }
            Normalized::Event(i) => {
                if !i.up && !self.engine.phys_down().contains(i.key) {
                    self.shared.notice_the_front();
                }
                let tid = self.shared.focus_tid.load(Ordering::Relaxed);
                if tid != 0 && starts_a_shortcut(&i, &cfg.keyboard, self.engine.phys_down()) {
                    // The answer takes a few milliseconds, so it is there before the next key.
                    // SAFETY: posting a message to a thread id; harmless if the thread is gone.
                    unsafe { PostThreadMessageW(tid, crate::context::WM_CTX_ASK, 0, 0) };
                }
                let ctx = ContextView::unpack(self.shared.context.load(Ordering::Acquire));
                self.engine.on_key(i, ctx, &mut self.out);
            }
        }
        let n = self.out.ops().len();
        let swallow = if n == 0 {
            true
        } else if self.barrier_clear(raw.t_ms) && matches!(self.out.ops()[0], OutOp::Native) {
            self.push_ops(n, true, None);
            false
        } else {
            self.push_ops(n, false, Some(raw));
            true
        };
        self.out.clear();
        self.drain_events();
        if self.overflowed {
            // The ring was full: pass this event natively; hard release once it drains.
            self.overflowed = false;
            if let Ok(mut q) = self.shared.cmds.lock() {
                q.push_back(HookCmd::Control(Control::HardRelease));
            }
            return false;
        }
        swallow
    }

    fn on_control(&mut self, c: Control) {
        self.engine.on_control(c, &mut self.out);
        let n = self.out.ops().len();
        self.push_ops(n, false, None);
        self.out.clear();
        self.drain_events();
    }
}

/// Control or Command goes down, whichever key plays that part (`down`: the keys held before).
fn starts_a_shortcut(i: &KeyInput, keyboard: &KeyboardProfile, down: KeySet) -> bool {
    let plays = keyboard.role_of(i.key).is_some_and(|r| matches!(r.role(), Role::Cmd | Role::Ctrl));
    plays && !i.up && !down.contains(i.key)
}

unsafe extern "system" fn ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && lparam != 0 {
        // SAFETY: for HC_ACTION, lparam points to a KBDLLHOOKSTRUCT valid for this call.
        let kb = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let raw = KbdRaw {
            vk: kb.vkCode,
            scan: kb.scanCode,
            flags: kb.flags,
            extra: kb.dwExtraInfo as u64,
            t_ms: now_ms(),
        };
        let swallow = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            HOOK.with(|h| match h.try_borrow_mut() {
                Ok(mut g) => match g.as_mut() {
                    Some(st) if !st.shared.faulted.load(Ordering::Relaxed) => {
                        st.shared.hook_callbacks.fetch_add(1, Ordering::Relaxed);
                        st.on_event(&raw)
                    }
                    _ => false,
                },
                Err(_) => false,
            })
        }))
        .unwrap_or_else(|_| {
            // Poisoned: pass this and every later event; the main thread exits so the supervisor
            // releases the ledger and restarts a fresh worker.
            HOOK.with(|h| {
                if let Ok(g) = h.try_borrow()
                    && let Some(st) = g.as_ref()
                {
                    st.shared.faulted.store(true, Ordering::Release);
                }
            });
            false
        });
        if swallow {
            return 1;
        }
    }
    // SAFETY: forwarding the unmodified hook arguments.
    unsafe { CallNextHookEx(std::ptr::null_mut() as HHOOK, code, wparam, lparam) }
}

fn install_hook() -> HHOOK {
    // SAFETY: a global low-level keyboard hook with our callback; module handle of this exe.
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_proc), GetModuleHandleW(std::ptr::null()), 0) }
}

/// Keys Windows already sees down (for the startup resync): modifiers only.
fn async_modifiers_down() -> KeySet {
    let mut s = KeySet::EMPTY;
    for k in [
        Key::ControlLeft,
        Key::ControlRight,
        Key::ShiftLeft,
        Key::ShiftRight,
        Key::AltLeft,
        Key::AltRight,
        Key::MetaLeft,
        Key::MetaRight,
    ] {
        // SAFETY: plain query of the async key state.
        if unsafe { GetAsyncKeyState(k.vk() as i32) } as u16 & 0x8000 != 0 {
            s.insert(k);
        }
    }
    s
}

/// Start T1. Returns once the hook is installed (or failed).
pub fn spawn_hook_thread(
    shared: Arc<Shared>,
    cfg: Arc<EngineConfig>,
    producer: rtrb::Producer<InjOp>,
    ui: SyncSender<UiEvent>,
) -> Result<std::thread::JoinHandle<()>, String> {
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(), String>>();
    let handle = std::thread::Builder::new()
        .name("ku-hook".into())
        .spawn(move || {
            // SAFETY: adjusting our own thread's priority.
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
            let mut msg: MSG = unsafe_zeroed_msg();
            // SAFETY: creates this thread's message queue.
            unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), WM_USER, WM_USER, PM_NOREMOVE) };
            // SAFETY: no preconditions.
            shared.hook_tid.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
            shared.mask_vk.store(cfg.engine.mask_vk, Ordering::Relaxed);
            shared.echo_timeout_ms.store(cfg.engine.echo_timeout_min_ms.max(20), Ordering::Relaxed);
            let mut engine = Engine::new(cfg);
            engine.resync(async_modifiers_down());
            shared.run_mode.store(encode_mode(engine.run_mode()), Ordering::Relaxed);
            HOOK.with(|h| {
                *h.borrow_mut() = Some(HookState {
                    engine,
                    out: OutBuf::new(),
                    shared: Arc::clone(&shared),
                    producer,
                    ui,
                    seq: 0,
                    echo_through: 0,
                    last_push_ms: now_ms(),
                    overflowed: false,
                });
            });
            let mut hook = install_hook();
            if hook.is_null() {
                let _ = ready_tx.send(Err(format!(
                    "installing the keyboard hook failed (error {})",
                    crate::util::last_error()
                )));
                return;
            }
            shared.hook_installed.store(true, Ordering::Release);
            let _ = ready_tx.send(Ok(()));
            // SAFETY: a thread timer (no window) posting WM_TIMER to this thread's queue.
            let timer = unsafe { SetTimer(std::ptr::null_mut(), 0, 250, None) };
            loop {
                // SAFETY: valid MSG buffer; null hwnd = all messages of this thread.
                let r = unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) };
                if r == 0 || r == -1 {
                    break;
                }
                if msg.message == WM_TIMER {
                    let now = now_ms();
                    HOOK.with(|h| {
                        if let Some(st) = h.borrow_mut().as_mut() {
                            st.on_control(Control::Tick { now_ms: now });
                        }
                    });
                    continue;
                }
                if msg.message != WM_HOOK_CMD {
                    // SAFETY: standard dispatch of a message we received.
                    unsafe {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    continue;
                }
                let cmds: Vec<HookCmd> = match shared.cmds.lock() {
                    Ok(mut q) => q.drain(..).collect(),
                    Err(_) => Vec::new(),
                };
                let mut quit = false;
                for cmd in cmds {
                    match cmd {
                        HookCmd::Control(c) => {
                            if let Control::SetConfig(ref new) = c {
                                shared.mask_vk.store(new.engine.mask_vk, Ordering::Relaxed);
                                shared
                                    .echo_timeout_ms
                                    .store(new.engine.echo_timeout_min_ms.max(20), Ordering::Relaxed);
                            }
                            HOOK.with(|h| {
                                if let Some(st) = h.borrow_mut().as_mut() {
                                    st.on_control(c);
                                }
                            });
                        }
                        HookCmd::Rehook => {
                            if !shared.unhooked.load(Ordering::Acquire) {
                                let new = install_hook();
                                if !new.is_null() {
                                    // SAFETY: removing the previous hook we installed.
                                    unsafe { UnhookWindowsHookEx(hook) };
                                    hook = new;
                                }
                            }
                            HOOK.with(|h| {
                                if let Some(st) = h.borrow_mut().as_mut() {
                                    st.on_control(Control::HardRelease);
                                }
                            });
                        }
                        HookCmd::SetUnhooked(off) => {
                            let was = shared.unhooked.swap(off, Ordering::AcqRel);
                            if off && !was {
                                HOOK.with(|h| {
                                    if let Some(st) = h.borrow_mut().as_mut() {
                                        st.on_control(Control::HardRelease);
                                    }
                                });
                                // SAFETY: removing our hook.
                                unsafe { UnhookWindowsHookEx(hook) };
                                hook = std::ptr::null_mut();
                                shared.hook_installed.store(false, Ordering::Release);
                            } else if !off && was {
                                hook = install_hook();
                                shared.hook_installed.store(!hook.is_null(), Ordering::Release);
                                HOOK.with(|h| {
                                    if let Some(st) = h.borrow_mut().as_mut() {
                                        st.on_control(Control::HardRelease);
                                    }
                                });
                            }
                        }
                        HookCmd::Ping(t) => shared.last_pong_ms.store(t, Ordering::Release),
                        HookCmd::Shutdown => quit = true,
                    }
                }
                if quit {
                    break;
                }
            }
            // Shutdown: hard release, let the injector drain, unhook.
            HOOK.with(|h| {
                if let Some(st) = h.borrow_mut().as_mut() {
                    st.on_control(Control::HardRelease);
                }
            });
            std::thread::sleep(std::time::Duration::from_millis(100));
            // SAFETY: our timer and hook.
            unsafe {
                KillTimer(std::ptr::null_mut(), timer);
                if !hook.is_null() {
                    UnhookWindowsHookEx(hook);
                }
            }
            shared.hook_installed.store(false, Ordering::Release);
            HOOK.with(|h| *h.borrow_mut() = None);
        })
        .map_err(|e| e.to_string())?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(handle),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("the hook thread exited".into()),
    }
}

fn unsafe_zeroed_msg() -> MSG {
    // SAFETY: MSG is plain data; all-zero is a valid value.
    unsafe { std::mem::zeroed() }
}

pub fn new_ring() -> (rtrb::Producer<InjOp>, rtrb::Consumer<InjOp>) {
    rtrb::RingBuffer::new(RING_CAP)
}

// ------------------------------------------------------------------------------------------------
// Injector (T2)
// ------------------------------------------------------------------------------------------------

/// A key as the ledger knows it: (vk, scan, extended).
type Slot = (u16, u16, bool);

#[derive(Clone, Copy)]
struct LedgerStep {
    down: bool,
    slot: Slot,
    /// Its place in the batch.
    at: usize,
}

/// While a secure desktop is in front (a UAC prompt, the lock screen), Windows takes no input from us. A key
/// whose release was in the part of a batch that did not go out is still down in the apps: it is owed.
fn settle(owed: &mut Vec<Slot>, steps: &[LedgerStep], sent: usize) {
    for s in steps {
        if s.at < sent || !s.down {
            owed.retain(|o| *o != s.slot);
        }
        if s.at >= sent && !s.down {
            owed.push(s.slot);
        }
    }
}

/// What to let go of before a batch: not the keys in it. The engine counts those as it wrote them, and would
/// take a release that it did not order for one from outside.
fn due(owed: &[Slot], steps: &[LedgerStep]) -> Vec<Slot> {
    owed.iter().copied().filter(|o| steps.iter().all(|s| s.slot != *o)).collect()
}

struct Injector {
    shared: Arc<Shared>,
    batch: Vec<INPUT>,
    /// What the batch does to the ledger, around its SendInput.
    ledger: Vec<LedgerStep>,
    /// Keys that go up as soon as Windows takes input again.
    owed: Vec<Slot>,
    last_seq: Option<u32>,
    scan_cache: std::collections::HashMap<(usize, u8), (u16, bool)>,
}

fn kb_input(vk: u16, scan: u16, flags: u32, extra: u64) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: extra as usize },
        },
    }
}

impl Injector {
    fn marker(&self, f: u8, seq: u32) -> u64 {
        Marker { flags: f, nonce: self.shared.nonce, seq }.encode()
    }

    /// VK + scan for an output key. Layout keys take their scan from the foreground layout.
    fn vk_scan(&mut self, k: Key) -> (u16, u16, bool) {
        let vk = k.vk();
        let layout_key = matches!(k.class(), KeyClass::Letter | KeyClass::Digit | KeyClass::Punct);
        if layout_key {
            let hkl = self.shared.hkl.load(Ordering::Relaxed);
            if let Some((scan, ext)) = self.scan_cache.get(&(hkl, vk)) {
                return (vk as u16, *scan, *ext);
            }
            // SAFETY: plain translation query; hkl 0 = the calling thread's layout.
            let sc = unsafe { MapVirtualKeyExW(vk as u32, MAPVK_VK_TO_VSC_EX, hkl as _) };
            if sc != 0 {
                let ext = sc & 0xFF00 == 0xE000;
                let scan = (sc & 0xFF) as u16;
                self.scan_cache.insert((hkl, vk), (scan, ext));
                return (vk as u16, scan, ext);
            }
        }
        (vk as u16, k.scan() & 0xFF, k.is_extended())
    }

    fn key(&mut self, k: Key, up: bool, seq: u32) {
        let (vk, scan, ext) = self.vk_scan(k);
        let mut f = 0;
        if ext {
            f |= KEYEVENTF_EXTENDEDKEY;
        }
        if up {
            f |= KEYEVENTF_KEYUP;
        }
        let extra = self.marker(0, seq);
        self.ledger.push(LedgerStep { down: !up, slot: (vk, scan, ext), at: self.batch.len() });
        self.batch.push(kb_input(vk, scan, f, extra));
        self.last_seq = Some(seq);
    }

    fn flush(&mut self) {
        if self.batch.is_empty() {
            if let Some(s) = self.last_seq.take() {
                self.publish(s);
            }
            return;
        }
        self.pay_owed();
        if let Some(g) = &self.shared.guardian {
            for LedgerStep { slot: (vk, scan, ext), .. } in self.ledger.iter().filter(|s| s.down) {
                g.add(*vk, *scan, *ext);
            }
        }
        // SAFETY: a valid array of INPUT structures of the declared size.
        let sent = unsafe {
            SendInput(self.batch.len() as u32, self.batch.as_ptr(), std::mem::size_of::<INPUT>() as i32)
        } as usize;
        if let Some(g) = &self.shared.guardian {
            for LedgerStep { slot: (vk, scan, ext), .. } in
                self.ledger.iter().filter(|s| !s.down && s.at < sent)
            {
                g.remove(*vk, *scan, *ext);
            }
        }
        settle(&mut self.owed, &self.ledger, sent);
        self.batch.clear();
        self.ledger.clear();
        if let Some(s) = self.last_seq.take() {
            self.publish(s);
        }
    }

    /// Try again to let go of what is owed. Until Windows takes input, this changes nothing.
    fn pay_owed(&mut self) {
        let due = due(&self.owed, &self.ledger);
        let mask = self.shared.mask_vk.load(Ordering::Relaxed) as u16;
        if due.is_empty() || !recovery_release(&due, mask) {
            return;
        }
        self.owed.retain(|o| !due.contains(o));
        for (vk, scan, ext) in due {
            if let Some(g) = &self.shared.guardian {
                g.remove(vk, scan, ext);
            }
        }
    }

    fn publish(&self, seq: u32) {
        self.shared.injected_at_ms.store(now_ms(), Ordering::Release);
        self.shared.injected_through.store(seq, Ordering::Release);
    }

    fn run_script(&mut self, script: &Script, first_seq: u32) {
        // Same numbering as the hook thread's `next_seq` (skips 0 and the reserved range).
        let mut seq = first_seq;
        let mut first = true;
        let mut take_seq = || {
            if first {
                first = false;
                return seq;
            }
            loop {
                seq = seq.wrapping_add(1);
                if seq != 0 && !Marker::is_reserved_seq(seq) {
                    return seq;
                }
            }
        };
        for e in script.events() {
            match e {
                ScriptEvent::Key { key, up } => {
                    let s = take_seq();
                    self.key(key, up, s);
                }
                ScriptEvent::Unicode { unit, up } => {
                    let s = take_seq();
                    let mut f = KEYEVENTF_UNICODE;
                    if up {
                        f |= KEYEVENTF_KEYUP;
                    }
                    let extra = self.marker(0, s);
                    self.batch.push(kb_input(0, unit, f, extra));
                    self.last_seq = Some(s);
                }
                ScriptEvent::WaitMs(ms) => {
                    self.flush();
                    let until = now_ms() + ms as u64;
                    while now_ms() < until && !self.shared.shutdown.load(Ordering::Relaxed) {
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
            }
            if self.batch.len() >= 64 {
                self.flush();
            }
        }
        self.flush();
    }
}

/// Start T2.
pub fn spawn_injector(
    shared: Arc<Shared>,
    mut consumer: rtrb::Consumer<InjOp>,
    actions: Sender<Call>,
    ui: SyncSender<UiEvent>,
) -> std::thread::JoinHandle<()> {
    let sh = Arc::clone(&shared);
    let h = std::thread::Builder::new()
        .name("ku-inject".into())
        .spawn(move || {
            // SAFETY: adjusting our own thread's priority.
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
            let mut inj = Injector {
                shared: sh,
                batch: Vec::with_capacity(256),
                ledger: Vec::with_capacity(256),
                owed: Vec::new(),
                last_seq: None,
                scan_cache: std::collections::HashMap::new(),
            };
            loop {
                let mut did = false;
                while let Ok(op) = consumer.pop() {
                    did = true;
                    match op {
                        InjOp::Key { key, up, seq } => inj.key(key, up, seq),
                        InjOp::Raw { vk, scan, ext, up, seq } => {
                            let mut f = 0;
                            if ext {
                                f |= KEYEVENTF_EXTENDEDKEY;
                            }
                            if up {
                                f |= KEYEVENTF_KEYUP;
                            }
                            let extra = inj.marker(mflags::REINJECT, seq);
                            inj.batch.push(kb_input(vk, scan, f, extra));
                            inj.last_seq = Some(seq);
                        }
                        InjOp::Mask { down, up } => {
                            let vk = inj.shared.mask_vk.load(Ordering::Relaxed) as u16;
                            let d = inj.marker(mflags::MASK, down);
                            let u = inj.marker(mflags::MASK, up);
                            inj.batch.push(kb_input(vk, 0, 0, d));
                            inj.batch.push(kb_input(vk, 0, KEYEVENTF_KEYUP, u));
                            inj.last_seq = Some(up);
                        }
                        InjOp::Script { script, first_seq } => {
                            inj.flush();
                            inj.run_script(&script, first_seq);
                        }
                        InjOp::Call(c) => {
                            // "Release modifiers, then call the API".
                            inj.flush();
                            let _ = actions.send(c);
                        }
                        InjOp::Notify(n) => {
                            let _ = ui.try_send(UiEvent::Notice(n));
                        }
                        InjOp::LedgerClear(k) => {
                            if let Some(g) = &inj.shared.guardian {
                                g.remove(k.vk() as u16, k.scan() & 0xFF, k.is_extended());
                            }
                        }
                    }
                    if inj.batch.len() >= 200 {
                        inj.flush();
                    }
                }
                inj.flush();
                if inj.shared.shutdown.load(Ordering::Acquire) {
                    break;
                }
                if !did {
                    inj.pay_owed();
                    std::thread::park_timeout(std::time::Duration::from_millis(100));
                }
            }
        })
        .expect("spawn injector");
    let _ = shared.injector.set(h.thread().clone());
    h
}

/// Inject a tap outside the hook's sequence (action thread), e.g. a Num Lock tap.
pub fn inject_tap_noseq(shared: &Shared, k: Key) {
    let vk = k.vk() as u16;
    let scan = k.scan() & 0xFF;
    let ext = if k.is_extended() { KEYEVENTF_EXTENDEDKEY } else { 0 };
    let extra = Marker { flags: mflags::NOSEQ, nonce: shared.nonce, seq: 0 }.encode();
    let inputs = [kb_input(vk, scan, ext, extra), kb_input(vk, scan, ext | KEYEVENTF_KEYUP, extra)];
    // SAFETY: two valid INPUT structures.
    unsafe { SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
}

/// Key-ups for these ledger slots (nonce 0, RECOVERY), a mask before Alt/Win: for the supervisor when the
/// worker is gone, and for what the injector owes. False when Windows did not take all of them.
pub fn recovery_release(entries: &[(u16, u16, bool)], mask_vk: u16) -> bool {
    let mut inputs = Vec::new();
    let extra = Marker { flags: mflags::RECOVERY, nonce: 0, seq: 0 }.encode();
    let mut masked = false;
    for (vk, scan, ext) in entries {
        let is_alt_win = matches!(*vk, 0x12 | 0xA4 | 0xA5 | 0x5B | 0x5C);
        if is_alt_win && !masked {
            inputs.push(kb_input(mask_vk, 0, 0, extra));
            inputs.push(kb_input(mask_vk, 0, KEYEVENTF_KEYUP, extra));
            masked = true;
        }
        let mut f = KEYEVENTF_KEYUP;
        if *ext {
            f |= KEYEVENTF_EXTENDEDKEY;
        }
        inputs.push(kb_input(*vk, *scan, f, extra));
    }
    if inputs.is_empty() {
        return true;
    }
    // SAFETY: a valid array of INPUT structures.
    let sent =
        unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    sent as usize == inputs.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_config::compile::{AdvisoryFacts, HostFacts, compile};
    use samehands_config::{FileKind, SourceFile, with_builtins};

    #[test]
    fn a_release_that_windows_did_not_take_is_owed_until_the_key_moves_again() {
        const ALT: Slot = (0xA4, 0x38, false);
        const TAB: Slot = (0x09, 0x0F, false);
        let step = |down, slot, at| LedgerStep { down, slot, at };
        let mut owed = Vec::new();
        // ⌘Tab: Alt and Tab go down, Tab goes up.
        settle(&mut owed, &[step(true, ALT, 0), step(true, TAB, 1), step(false, TAB, 2)], 3);
        assert!(owed.is_empty());
        // A UAC prompt is in front: the release of Alt does not go out, also not the second time.
        settle(&mut owed, &[step(false, ALT, 0)], 0);
        settle(&mut owed, &[step(false, ALT, 0)], 0);
        assert_eq!(owed, [ALT]);
        // A press that does not go out changes nothing about it.
        settle(&mut owed, &[step(true, ALT, 0)], 0);
        assert_eq!(owed, [ALT]);
        // Down again for a new shortcut, then up: nothing is owed any more.
        settle(&mut owed, &[step(true, ALT, 0), step(false, ALT, 1)], 2);
        assert!(owed.is_empty());
        // Only the first part of a batch went out.
        settle(&mut owed, &[step(false, TAB, 0), step(false, ALT, 2)], 1);
        assert_eq!(owed, [ALT]);
        // A batch that presses it again settles it. Without that, it goes up before the batch.
        assert_eq!(due(&owed, &[step(true, ALT, 0), step(true, TAB, 1)]), []);
        assert_eq!(due(&owed, &[step(true, TAB, 0)]), [ALT]);
        assert_eq!(due(&owed, &[]), [ALT]);
    }

    /// The config on a PC with these settings, after the Restart they need.
    fn config(text: &str) -> Arc<EngineConfig> {
        let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, text)]);
        let build = |active_map| {
            let facts = HostFacts { active_map, ..HostFacts::default() };
            compile(&files, &facts, &AdvisoryFacts::default(), 1, false)
        };
        build(Some(build(None).keyboard.desired_map)).config
    }

    /// Do these keys, pressed on the keyboard, start a shortcut?
    fn start(text: &str, keys: &[Key]) -> Vec<bool> {
        let cfg = config(text);
        let event = |key: Key, up| {
            let os_key = cfg.below_hook.os_key(key);
            KeyInput { key: cfg.below_hook.physical(os_key), os_key, vk: os_key.vk(), up, t_ms: 0 }
        };
        let starts = |key: &Key| {
            let (down, up) = (event(*key, false), event(*key, true));
            let mut held = KeySet::EMPTY;
            held.insert(down.key);
            assert!(!starts_a_shortcut(&down, &cfg.keyboard, held), "{key:?} repeats while it is held");
            assert!(!starts_a_shortcut(&up, &cfg.keyboard, held), "{key:?} goes up");
            starts_a_shortcut(&down, &cfg.keyboard, KeySet::EMPTY)
        };
        keys.iter().map(starts).collect()
    }

    #[test]
    fn control_and_command_going_down_start_a_shortcut() {
        let keys =
            [Key::MetaLeft, Key::ControlLeft, Key::ControlRight, Key::AltLeft, Key::ShiftLeft, Key::KeyC];
        assert_eq!(start("version = 1\n", &keys), [true, true, true, false, false, false]);
    }

    #[test]
    fn any_key_can_be_control_or_command() {
        let roles = "version = 1\n[keyboard.apple.roles.mac]\n";
        let caps = format!("{roles}CapsLock = \"lctrl\"\n");
        assert_eq!(start(&caps, &[Key::CapsLock, Key::ControlLeft, Key::MetaLeft]), [true; 3]);
        // As on a keyboard made for Windows: the key beside the space bar is Alt.
        let swapped = format!("{roles}AltLeft = \"lcmd\"\nMetaLeft = \"lopt\"\n");
        assert_eq!(start(&swapped, &[Key::AltLeft, Key::MetaLeft]), [true, false]);
    }
}
