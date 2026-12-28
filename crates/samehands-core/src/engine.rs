//! The engine state machine (design §4.6–§4.11, §4.16): pure, deterministic, allocation-free per
//! event. The host glue feeds normalized key events and controls; the engine answers with a
//! sequence of [`OutOp`]s in which [`OutOp::Native`] marks where the physical event itself goes.
//!
//! Model: `os` is what Windows believes is down (folded from passed and injected events);
//! `phys` is what the user physically holds. Every decision about an up event is made against
//! `os`, so no configuration can leave a key stuck at the OS.

use crate::binding::{Binding, FireOn, Repeat, SessionKey, Stroke};
use crate::chord::Os;
use crate::config::{EngineConfig, Gate};
use crate::context::ContextView;
use crate::key::{KEY_COUNT, Key, KeySet};
use crate::keymap::{BindingIdx, ContextMode, ContextTable};
use crate::mods::{ModClass, Mods, OutMods, mod_of_key};
use crate::normalize::KeyInput;
use crate::role::{Role, RolePolicy, RoleSet, RoleSide, SideSet};
use arrayvec::ArrayVec;
use std::sync::Arc;

pub use crate::binding::Call;

/// One output operation.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum OutOp {
    /// The current physical event goes to the OS at this position.
    Native,
    /// Inject a key down (an OS key).
    Down(Key),
    /// Inject a key up.
    Up(Key),
    /// Tap the mask key (`mask_vk`, vkE8): breaks "modifier released alone" detection.
    Mask,
    /// Run a script (text/macro) with the injector; modifiers were already released.
    Script(Arc<crate::binding::Script>),
    /// Run an API call on the action thread (after the keys before it were injected).
    Call(Call),
    /// Show a notice (rate-limited by the shell).
    Notify(Arc<str>),
    /// A key the engine had injected down was released natively: free its ledger slot.
    LedgerClear(Key),
}

pub const OUT_CAP: usize = 256;

/// Fixed-capacity output buffer.
#[derive(Debug, Default)]
pub struct OutBuf {
    ops: ArrayVec<OutOp, OUT_CAP>,
    overflow: bool,
}

impl OutBuf {
    pub fn new() -> OutBuf {
        OutBuf { ops: ArrayVec::new(), overflow: false }
    }
    #[inline]
    pub fn push(&mut self, op: OutOp) {
        if self.ops.try_push(op).is_err() {
            self.overflow = true;
        }
    }
    pub fn clear(&mut self) {
        self.ops.clear();
        self.overflow = false;
    }
    pub fn ops(&self) -> &[OutOp] {
        &self.ops
    }
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
    pub fn overflowed(&self) -> bool {
        self.overflow
    }
    /// True if the event passes natively with nothing before it (the fast path).
    pub fn native_first(&self) -> bool {
        matches!(self.ops.first(), Some(OutOp::Native))
    }
    pub fn drain(&mut self) -> arrayvec::Drain<'_, OutOp, OUT_CAP> {
        self.overflow = false;
        self.ops.drain(..)
    }
}

pub mod pause {
    pub const USER: u8 = 1;
    pub const RESTART_REQUIRED: u8 = 2;
    pub const BELOW_HOOK_OFF: u8 = 4;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RunMode {
    Active,
    /// PowerToys Keyboard Manager is enabled: pass everything (log only).
    Shadow,
    /// Pass everything; reasons in [`pause`].
    Paused(u8),
}

#[derive(Clone, Debug)]
pub enum Control {
    SetConfig(Arc<EngineConfig>),
    SetRunMode(RunMode),
    /// Toggle the user pause (tray, panic press 2).
    TogglePause,
    /// Foreground changed: soft release.
    FocusChanged,
    /// Lock, desktop switch, suspend, device removed, rehook, end session.
    HardRelease,
    /// Periodic tick: session timeouts, release_all watchdog.
    Tick {
        now_ms: u64,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EngineEvent {
    ModeChanged(RunMode),
    /// Panic press 1: the keyboard was reset; the glue rehooks.
    PanicReset,
    BelowHookDemoted {
        scan: u16,
    },
    ConfigApplied {
        generation: u32,
    },
    /// A chord nothing binds was swallowed (shape only, never the key).
    UnmappedChord {
        roles: RoleSet,
    },
    Overflow,
}

/// What a physical key's up does (latched at press time).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Latch {
    #[default]
    None,
    Native,
    Swallow,
    Remap(Key),
    Replay(BindingIdx),
    Session,
    MaterializeExact {
        pressed: Mods,
    },
}

#[derive(Clone, Copy, Default, Debug)]
struct OsModel {
    down: KeySet,
    /// Keys whose current down came from our injection.
    injected: KeySet,
    /// Restored modifiers: their bare release is masked (mask case 2).
    needs_mask: KeySet,
    /// No non-modifier key went down at the OS since the last modifier went down.
    bare: bool,
}

impl OsModel {
    #[inline]
    fn press(&mut self, k: Key, injected: bool) {
        let fresh = self.down.insert(k);
        if fresh {
            if injected {
                self.injected.insert(k);
            } else {
                self.injected.remove(k);
            }
        } else if injected {
            self.injected.insert(k);
        }
        if k.is_modifier() {
            if fresh {
                self.bare = true;
            }
        } else {
            self.bare = false;
        }
    }
    #[inline]
    fn release(&mut self, k: Key) {
        self.down.remove(k);
        self.injected.remove(k);
        self.needs_mask.remove(k);
    }
    #[inline]
    fn mods(&self) -> Mods {
        let mut m = Mods::NONE;
        for k in [
            Key::ControlLeft,
            Key::ShiftLeft,
            Key::AltLeft,
            Key::MetaLeft,
            Key::ControlRight,
            Key::ShiftRight,
            Key::AltRight,
            Key::MetaRight,
        ] {
            if self.down.contains(k) {
                m.add_key(k);
            }
        }
        m
    }
}

#[derive(Clone, Debug)]
struct Session {
    cfg: Arc<EngineConfig>,
    spec: u16,
    owner: RoleSet,
    /// Modifiers this session pressed at the OS.
    hold: Mods,
    started_ms: u64,
}

/// The engine. Only the hook thread mutates it.
pub struct Engine {
    cfg: Arc<EngineConfig>,
    mode: RunMode,
    demoted: bool,
    phys: KeySet,
    stale: KeySet,
    os: OsModel,
    /// OS keys of held native role keys that the engine released at the OS.
    suppressed: KeySet,
    /// Physical modifier keys held while the engine consumed a key-down (mask case 6).
    consumed: KeySet,
    /// ⌘, ⌥ or ⌃ has been used with another key since the last modifier went down.
    chorded: bool,
    latch: [Latch; KEY_COUNT],
    session: Option<Session>,
    tap: Option<(Key, u64)>,
    deferred: Option<(OutOp, u64)>,
    panic_last: Option<u64>,
    events: ArrayVec<EngineEvent, 32>,
    now: u64,
}

const RELEASE_ALL_WATCHDOG_MS: u64 = 1000;

impl Engine {
    pub fn new(cfg: Arc<EngineConfig>) -> Engine {
        Engine {
            cfg,
            mode: RunMode::Active,
            demoted: false,
            phys: KeySet::EMPTY,
            stale: KeySet::EMPTY,
            os: OsModel::default(),
            suppressed: KeySet::EMPTY,
            consumed: KeySet::EMPTY,
            chorded: false,
            latch: [Latch::None; KEY_COUNT],
            session: None,
            tap: None,
            deferred: None,
            panic_last: None,
            events: ArrayVec::new(),
            now: 0,
        }
    }

    pub fn config(&self) -> &Arc<EngineConfig> {
        &self.cfg
    }

    /// Requested mode (tray/panic), before demotion and the gate are applied.
    pub fn requested_mode(&self) -> RunMode {
        self.mode
    }

    /// Effective run mode.
    pub fn run_mode(&self) -> RunMode {
        let mut reasons = 0;
        if self.demoted || self.cfg.below_hook.gate == Gate::RestartRequired {
            reasons |= pause::RESTART_REQUIRED;
        }
        if self.cfg.below_hook.gate == Gate::BelowHookOff {
            reasons |= pause::BELOW_HOOK_OFF;
        }
        match self.mode {
            RunMode::Active | RunMode::Shadow if reasons == 0 => self.mode,
            RunMode::Active | RunMode::Shadow => RunMode::Paused(reasons),
            RunMode::Paused(r) => RunMode::Paused(r | reasons),
        }
    }

    pub fn is_active(&self) -> bool {
        self.run_mode() == RunMode::Active
    }

    pub fn is_demoted(&self) -> bool {
        self.demoted
    }

    /// Keys the OS believes are down (by the engine's model).
    pub fn os_down(&self) -> KeySet {
        self.os.down
    }

    /// Keys the engine injected down and has not released (the ledger's view).
    pub fn os_injected(&self) -> KeySet {
        self.os.injected
    }

    pub fn phys_down(&self) -> KeySet {
        self.phys
    }

    pub fn session_active(&self) -> bool {
        self.session.is_some()
    }

    /// Nothing held, no session, nothing injected: safe for idle audits.
    pub fn is_idle(&self) -> bool {
        self.phys.is_empty() && self.session.is_none() && self.os.injected.is_empty()
    }

    pub fn pop_event(&mut self) -> Option<EngineEvent> {
        if self.events.is_empty() { None } else { Some(self.events.remove(0)) }
    }

    fn emit(&mut self, e: EngineEvent) {
        let _ = self.events.try_push(e);
    }

    /// Startup resync: keys already down at the OS (from `GetAsyncKeyState`) are foreign-held:
    /// their ups pass natively.
    pub fn resync(&mut self, os_down: KeySet) {
        for k in os_down.iter() {
            self.os.down.insert(k);
            self.phys.insert(self.cfg.below_hook.physical(k));
        }
    }

    // ------------------------------------------------------------------------------------------
    // Events
    // ------------------------------------------------------------------------------------------

    /// A physical key event.
    pub fn on_key(&mut self, ev: KeyInput, ctx: ContextView, out: &mut OutBuf) {
        self.now = ev.t_ms;
        let k = ev.key;
        let was_down = self.phys.contains(k);
        let mut repeat = !ev.up && was_down;
        if ev.up {
            self.phys.remove(k);
        } else {
            self.phys.insert(k);
        }
        let cfg = Arc::clone(&self.cfg);
        self.check_timeouts(&cfg, out);

        // 0. The panic chord comes first, on raw physical state.
        if !ev.up && !repeat && self.is_panic(&cfg, k) {
            self.panic(&cfg, out);
            self.finish(&cfg, out);
            return;
        }

        // 1. Stale keys: their up is swallowed; a held stale key re-announces itself by autorepeat.
        if self.stale.contains(k) {
            self.stale.remove(k);
            if ev.up {
                self.latch[k.index()] = Latch::None;
                self.after_up(out);
                self.finish(&cfg, out);
                return;
            }
            repeat = false;
        }

        // 2. A session ends when one of its owner roles is released (whatever the context).
        if ev.up
            && self.session.is_some()
            && let Some(rs) = cfg.keyboard.role_of(k)
        {
            let owner = self.session.as_ref().map(|s| s.owner).unwrap_or_default();
            if owner.contains(rs.role()) && !self.role_held(&cfg, rs.role()) {
                self.end_session(&cfg, out);
            }
        }

        // 3. A right Ctrl that the map moved out of ⌘'s way is Ctrl again, in every mode.
        if k == Key::ControlRight && cfg.below_hook.right_ctrl_moved() {
            self.moved_right_ctrl(&cfg, ev.up, repeat, out);
            if ev.up {
                self.after_up(out);
            }
            self.finish(&cfg, out);
            return;
        }

        // 4. Pass-through modes.
        if !self.is_active() {
            self.pass_through(ev, out);
            if ev.up {
                self.after_up(out);
            }
            self.finish(&cfg, out);
            return;
        }

        let table = Self::table_for(&cfg, ctx);
        if table.mode == ContextMode::Raw {
            self.raw_event(&cfg, ev, out);
        } else {
            match cfg.keyboard.role_of(k) {
                Some(rs) => {
                    if ev.up {
                        self.modifier_up(&cfg, table, ev, rs, out)
                    } else {
                        self.modifier_down(&cfg, ev, rs, repeat, out)
                    }
                }
                None => {
                    if ev.up {
                        self.key_up(&cfg, ev, out)
                    } else {
                        self.key_down(&cfg, table, ev, repeat, out)
                    }
                }
            }
        }
        if ev.up {
            self.after_up(out);
        }
        self.finish(&cfg, out);
    }

    /// Another tool's injected input (or another instance's echo): track the OS state only.
    pub fn on_foreign(&mut self, ev: KeyInput) {
        if ev.up {
            self.os.release(ev.os_key);
        } else {
            self.os.press(ev.os_key, false);
        }
    }

    /// A hardware scan the active map says cannot occur (design §4.7.4).
    pub fn on_impossible(&mut self, ev: KeyInput, scan: u16, out: &mut OutBuf) {
        self.now = ev.t_ms;
        let k = ev.key;
        let cfg = Arc::clone(&self.cfg);
        if ev.up {
            self.phys.remove(k);
            if self.stale.remove(k) {
                self.after_up(out);
                return;
            }
            if self.os.down.contains(ev.os_key) {
                out.push(OutOp::Native);
                self.os.release(ev.os_key);
            }
            self.after_up(out);
            return;
        }
        let repeat = self.phys.contains(k);
        self.phys.insert(k);
        if self.demoted {
            if self.stale.contains(k) {
                return;
            }
            // From the second press on the key is plain Windows input.
            out.push(OutOp::Native);
            self.os.press(ev.os_key, false);
            return;
        }
        if repeat {
            return;
        }
        self.hard_release(&cfg, out);
        self.stale.insert(k);
        self.demoted = true;
        self.emit(EngineEvent::BelowHookDemoted { scan });
        let m = self.run_mode();
        self.emit(EngineEvent::ModeChanged(m));
    }

    pub fn on_control(&mut self, c: Control, out: &mut OutBuf) {
        let cfg = Arc::clone(&self.cfg);
        match c {
            Control::SetConfig(new) => {
                let before = self.run_mode();
                let kb_changed = new.keyboard.hash != cfg.keyboard.hash || new.below_hook != cfg.below_hook;
                if kb_changed {
                    self.hard_release(&cfg, out);
                }
                for l in self.latch.iter_mut() {
                    if let Latch::Replay(_) = l {
                        *l = Latch::Swallow;
                    }
                }
                let generation = new.generation;
                self.cfg = new;
                let after = self.run_mode();
                if before == RunMode::Active && after != RunMode::Active && !kb_changed {
                    self.hard_release(&cfg, out);
                }
                self.emit(EngineEvent::ConfigApplied { generation });
                if before != after {
                    self.emit(EngineEvent::ModeChanged(after));
                }
            }
            Control::SetRunMode(m) => {
                let before = self.run_mode();
                let m = match m {
                    RunMode::Paused(_) => RunMode::Paused(pause::USER),
                    other => other,
                };
                if before == RunMode::Active && m != RunMode::Active {
                    self.hard_release(&cfg, out);
                }
                self.mode = m;
                let after = self.run_mode();
                if before != after {
                    self.emit(EngineEvent::ModeChanged(after));
                }
            }
            Control::TogglePause => {
                let m = if matches!(self.mode, RunMode::Paused(_)) {
                    RunMode::Active
                } else {
                    RunMode::Paused(pause::USER)
                };
                self.on_control(Control::SetRunMode(m), out);
            }
            Control::FocusChanged => self.soft_release(&cfg, out),
            Control::HardRelease => self.hard_release(&cfg, out),
            Control::Tick { now_ms } => {
                self.now = now_ms;
                self.check_timeouts(&cfg, out);
            }
        }
        self.finish(&cfg, out);
    }

    // ------------------------------------------------------------------------------------------
    // Dispatch
    // ------------------------------------------------------------------------------------------

    fn table_for(cfg: &EngineConfig, ctx: ContextView) -> &ContextTable {
        let id = if ctx.generation == cfg.generation { ctx.id } else { 0 };
        cfg.keymap.context(id)
    }

    fn finish(&mut self, cfg: &EngineConfig, out: &mut OutBuf) {
        if out.overflowed() {
            out.clear();
            self.hard_release(cfg, out);
            self.emit(EngineEvent::Overflow);
        }
    }

    /// Press and release the real Right Ctrl for the key under the spare scan. Left ⌘ is the same key
    /// to Windows, so it stays down while ⌘ is held.
    fn moved_right_ctrl(&mut self, cfg: &EngineConfig, up: bool, repeat: bool, out: &mut OutBuf) {
        const CTRL: Key = Key::ControlRight;
        if !up {
            self.tap = None;
            if !repeat && !self.os.down.contains(CTRL) {
                self.suppressed.remove(CTRL);
                out.push(OutOp::Down(CTRL));
                self.os.press(CTRL, true);
            }
            return;
        }
        let cmd = cfg.below_hook.physical(CTRL);
        let cmd_held = self.phys.contains(cmd) && !self.stale.contains(cmd);
        if self.os.down.contains(CTRL) && !cmd_held {
            out.push(OutOp::Up(CTRL));
            self.os.release(CTRL);
        }
    }

    fn pass_through(&mut self, ev: KeyInput, out: &mut OutBuf) {
        out.push(OutOp::Native);
        if ev.up {
            let injected = self.os.injected.contains(ev.os_key);
            self.os.release(ev.os_key);
            if injected {
                out.push(OutOp::LedgerClear(ev.os_key));
            }
            self.latch[ev.key.index()] = Latch::None;
        } else {
            self.os.press(ev.os_key, false);
            self.latch[ev.key.index()] = Latch::Native;
        }
    }

    /// Remote desktops and VMs: pass everything, but keep ups consistent with swallowed downs.
    fn raw_event(&mut self, cfg: &EngineConfig, ev: KeyInput, out: &mut OutBuf) {
        if !ev.up {
            self.pass_through(ev, out);
            return;
        }
        match self.latch[ev.key.index()] {
            Latch::None | Latch::Native => {
                if ev.os_key.is_modifier() && !self.os.down.contains(ev.os_key) {
                    // Its down was swallowed (lazy Option) or it was suppressed: nothing to release.
                    self.suppressed.remove(ev.os_key);
                    return;
                }
                self.pass_through(ev, out);
            }
            _ => self.key_up(cfg, ev, out),
        }
    }

    fn modifier_down(
        &mut self,
        cfg: &EngineConfig,
        ev: KeyInput,
        rs: RoleSide,
        repeat: bool,
        out: &mut OutBuf,
    ) {
        let k = ev.key;
        let ok = ev.os_key;
        if !repeat {
            self.tap = if self.phys.len() == 1 { Some((k, self.now)) } else { None };
            self.chorded = false;
        }
        match cfg.keyboard.policy(rs.role()) {
            RolePolicy::Native => {
                if self.suppressed.contains(ok) {
                    // Physically held but released at the OS by us: stay released.
                    return;
                }
                out.push(OutOp::Native);
                self.os.press(ok, false);
            }
            RolePolicy::Lazy => {
                if self.os.down.contains(ok) {
                    return; // materialized: repeats are not needed
                }
                if !repeat {
                    self.mark_consumed(cfg);
                }
            }
        }
    }

    fn modifier_up(
        &mut self,
        cfg: &EngineConfig,
        table: &ContextTable,
        ev: KeyInput,
        rs: RoleSide,
        out: &mut OutBuf,
    ) {
        let k = ev.key;
        let ok = ev.os_key;
        let lone = match self.tap {
            Some((tk, t0)) if tk == k => {
                let to = cfg.keyboard.tap_timeout_ms as u64;
                to == 0 || self.now.saturating_sub(t0) <= to
            }
            _ => false,
        };
        if self.tap.map(|t| t.0) == Some(k) {
            self.tap = None;
        }
        let tap_binding = if lone { table.tap(rs.index()) } else { None };
        let policy = cfg.keyboard.policy(rs.role());
        if self.os.down.contains(ok) {
            let injected = self.os.injected.contains(ok);
            let mask =
                (tap_binding.is_some() && rs.role() == Role::Win) || self.need_mask(cfg, ok, false, Some(k));
            if mask {
                self.push_mask(out);
            }
            out.push(OutOp::Native);
            self.os.release(ok);
            if injected {
                out.push(OutOp::LedgerClear(ok));
            }
        } else {
            self.suppressed.remove(ok);
            if policy == RolePolicy::Lazy && lone && tap_binding.is_none() && cfg.engine.option_tap_alt {
                // A deliberate lone Option tap that should reach Windows as Alt.
                out.push(OutOp::Down(ok));
                out.push(OutOp::Up(ok));
            }
        }
        self.consumed.remove(k);
        if let Some(b) = tap_binding {
            self.run_tap(cfg, b, out);
        }
    }

    fn key_down(
        &mut self,
        cfg: &Arc<EngineConfig>,
        table: &ContextTable,
        ev: KeyInput,
        repeat: bool,
        out: &mut OutBuf,
    ) {
        let k = ev.key;
        self.tap = None;
        if repeat {
            self.key_repeat(cfg, ev, out);
            return;
        }

        let (roles, sides) = self.held_roles(cfg);
        if k != Key::Escape && !roles.intersect(RoleSet::SHORTCUT).is_empty() {
            self.chorded = true;
        }

        // Held session: listed keys act per the session table; any other key ends it first.
        if let Some(s) = self.session.as_ref() {
            let scfg = Arc::clone(&s.cfg);
            let spec_idx = s.spec as usize;
            let owner = s.owner;
            if self.owner_held(cfg, owner) {
                if let Some(spec) = scfg.keymap.sessions.get(spec_idx) {
                    match spec.key(k) {
                        // Autorepeat (key_repeat, Latch::Session) taps again only for `Tap`.
                        Some(SessionKey::Tap(st)) | Some(SessionKey::TapOnce(st)) => {
                            self.session_tap(cfg, spec.hold, st, out);
                            self.latch[k.index()] = Latch::Session;
                            return;
                        }
                        Some(SessionKey::Swallow) => {
                            // Latch::Session swallows the repeats and the release too.
                            self.latch[k.index()] = Latch::Session;
                            return;
                        }
                        Some(SessionKey::TapEnd(st)) => {
                            self.session_tap(cfg, spec.hold, st, out);
                            self.end_session(cfg, out);
                            self.latch[k.index()] = Latch::Swallow;
                            return;
                        }
                        Some(SessionKey::End) => {
                            self.end_session(cfg, out);
                            self.latch[k.index()] = Latch::Swallow;
                            return;
                        }
                        Some(SessionKey::Pass) => {
                            out.push(OutOp::Native);
                            self.os.press(ev.os_key, false);
                            self.latch[k.index()] = Latch::Native;
                            return;
                        }
                        // Esc is for the switcher, not for the window behind it.
                        None if k == Key::Escape => {
                            self.end_session(cfg, out);
                            self.latch[k.index()] = Latch::Swallow;
                            return;
                        }
                        None => self.end_session(cfg, out),
                    }
                } else {
                    self.end_session(cfg, out);
                }
            } else {
                self.end_session(cfg, out);
            }
        }

        let bound = table.lookup(k, roles, sides).filter(|b| !cfg.keymap.binding(*b).is_empty());

        // Esc is for what is in front (a menu, a panel, a dialog), whatever keys are still held. Only a
        // shortcut of its own, pressed with fresh keys, means something else.
        let used = self.chorded && !roles.intersect(RoleSet::SHORTCUT.with(Role::Shift)).is_empty();
        if k == Key::Escape && (used || bound.is_none() && roles.escape_goes_alone()) {
            self.emit_chord(cfg, Stroke { mods: OutMods::NONE, key: k }, true, out);
            self.latch[k.index()] = Latch::Swallow;
            return;
        }

        let (bidx, from_fallback) = match bound {
            Some(b) => (b, false),
            None => (table.fallback[roles.index()], true),
        };
        self.exec(cfg, bidx, ev, roles, from_fallback, out);
    }

    fn exec(
        &mut self,
        cfg: &Arc<EngineConfig>,
        bidx: BindingIdx,
        ev: KeyInput,
        roles: RoleSet,
        from_fallback: bool,
        out: &mut OutBuf,
    ) {
        let k = ev.key;
        let ok = ev.os_key;
        match cfg.keymap.binding(bidx) {
            Binding::Empty | Binding::Native => {
                self.restore_suppressed(cfg, out);
                out.push(OutOp::Native);
                self.os.press(ok, false);
                self.latch[k.index()] = Latch::Native;
            }
            Binding::Materialize { exact: None } => {
                self.restore_suppressed(cfg, out);
                for lk in self.phys.iter() {
                    if self.stale.contains(lk) || !self.is_lazy(cfg, lk) {
                        continue;
                    }
                    let lok = cfg.below_hook.os_key(lk);
                    if !self.os.down.contains(lok) {
                        out.push(OutOp::Down(lok));
                        self.os.press(lok, true);
                    }
                }
                out.push(OutOp::Native);
                self.os.press(ok, false);
                self.latch[k.index()] = Latch::Native;
            }
            Binding::Materialize { exact: Some(m) } => {
                let m = *m;
                for vm in self.os.mods().keys() {
                    if !m.accepts_key(vm) {
                        self.release_mod(cfg, vm, out);
                    }
                }
                let pressed = self.press_missing(m, out);
                out.push(OutOp::Native);
                self.os.press(ok, false);
                self.latch[k.index()] = Latch::MaterializeExact { pressed };
            }
            Binding::Swallow => {
                self.mark_consumed(cfg);
                self.latch[k.index()] = Latch::Swallow;
                if from_fallback && !roles.is_empty() {
                    self.emit(EngineEvent::UnmappedChord { roles });
                }
            }
            Binding::Remap { key } => {
                let key = *key;
                self.restore_suppressed(cfg, out);
                out.push(OutOp::Down(key));
                self.os.press(key, true);
                self.latch[k.index()] = Latch::Remap(key);
            }
            Binding::Keys { strokes, repeat } => {
                let repeat = *repeat;
                self.emit_strokes(cfg, strokes, out);
                self.latch[k.index()] =
                    if repeat == Repeat::Native { Latch::Replay(bidx) } else { Latch::Swallow };
            }
            Binding::Script { script, repeat, fire_on } => {
                let (script, repeat, fire_on) = (*script, *repeat, *fire_on);
                self.mark_consumed(cfg);
                let Some(sc) = cfg.keymap.scripts.get(script as usize) else {
                    self.latch[k.index()] = Latch::Swallow;
                    return;
                };
                let op = OutOp::Script(Arc::clone(sc));
                if fire_on == FireOn::ReleaseAll {
                    self.defer(op);
                    self.latch[k.index()] = Latch::Swallow;
                } else {
                    self.emit_script(cfg, op, out);
                    self.latch[k.index()] =
                        if repeat == Repeat::Native { Latch::Replay(bidx) } else { Latch::Swallow };
                }
            }
            Binding::Held { session } => {
                let session = *session;
                self.begin_session(cfg, session, roles, out);
                self.latch[k.index()] = Latch::Session;
            }
            Binding::Action { call, repeat, fire_on } => {
                let (call, repeat, fire_on) = (*call, *repeat, *fire_on);
                self.mark_consumed(cfg);
                if let Some(c) = cfg.keymap.calls.get(call as usize).copied() {
                    if fire_on == FireOn::ReleaseAll {
                        self.defer(OutOp::Call(c));
                    } else {
                        out.push(OutOp::Call(c));
                    }
                }
                self.latch[k.index()] = if repeat == Repeat::Native && fire_on == FireOn::Press {
                    Latch::Replay(bidx)
                } else {
                    Latch::Swallow
                };
            }
            Binding::Unsupported { notice, pass } => {
                let pass = *pass;
                if let Some(n) = cfg.keymap.notices.get(*notice as usize) {
                    out.push(OutOp::Notify(Arc::clone(n)));
                }
                if pass {
                    self.restore_suppressed(cfg, out);
                    out.push(OutOp::Native);
                    self.os.press(ok, false);
                    self.latch[k.index()] = Latch::Native;
                } else {
                    self.mark_consumed(cfg);
                    self.latch[k.index()] = Latch::Swallow;
                }
            }
        }
    }

    fn key_repeat(&mut self, cfg: &Arc<EngineConfig>, ev: KeyInput, out: &mut OutBuf) {
        let k = ev.key;
        match self.latch[k.index()] {
            Latch::None | Latch::Native | Latch::MaterializeExact { .. } => {
                out.push(OutOp::Native);
                self.os.press(ev.os_key, false);
            }
            Latch::Swallow => {}
            Latch::Remap(t) => {
                out.push(OutOp::Down(t));
                self.os.press(t, true);
            }
            Latch::Replay(bidx) => match cfg.keymap.binding(bidx) {
                Binding::Keys { strokes, .. } => self.emit_strokes(cfg, strokes, out),
                Binding::Script { script, .. } => {
                    if let Some(sc) = cfg.keymap.scripts.get(*script as usize) {
                        let op = OutOp::Script(Arc::clone(sc));
                        self.emit_script(cfg, op, out);
                    }
                }
                Binding::Action { call, .. } => {
                    if let Some(c) = cfg.keymap.calls.get(*call as usize).copied() {
                        out.push(OutOp::Call(c));
                    }
                }
                _ => {}
            },
            Latch::Session => {
                // Autorepeat inside a session repeats a tap key (holding Tab cycles).
                if let Some(s) = self.session.as_ref() {
                    let scfg = Arc::clone(&s.cfg);
                    if let Some(spec) = scfg.keymap.sessions.get(s.spec as usize)
                        && let Some(SessionKey::Tap(st)) = spec.key(k)
                    {
                        self.session_tap(cfg, spec.hold, st, out);
                    }
                }
            }
        }
    }

    fn key_up(&mut self, cfg: &EngineConfig, ev: KeyInput, out: &mut OutBuf) {
        let k = ev.key;
        let ok = ev.os_key;
        let latch = core::mem::take(&mut self.latch[k.index()]);
        match latch {
            Latch::None | Latch::Native => {
                out.push(OutOp::Native);
                let injected = self.os.injected.contains(ok);
                self.os.release(ok);
                if injected {
                    out.push(OutOp::LedgerClear(ok));
                }
            }
            Latch::Swallow | Latch::Replay(_) | Latch::Session => {}
            Latch::Remap(t) => {
                if self.os.down.contains(t) {
                    out.push(OutOp::Up(t));
                    self.os.release(t);
                }
            }
            Latch::MaterializeExact { pressed } => {
                out.push(OutOp::Native);
                self.os.release(ok);
                let keys: ArrayVec<Key, 8> = pressed.keys().collect();
                for m in keys.into_iter().rev() {
                    if self.os.down.contains(m) {
                        out.push(OutOp::Up(m));
                        self.os.release(m);
                    }
                }
                self.restore_suppressed(cfg, out);
            }
        }
    }

    fn after_up(&mut self, out: &mut OutBuf) {
        if self.phys.is_empty() {
            if let Some((op, _)) = self.deferred.take() {
                out.push(op);
            }
            self.consumed.clear();
            self.chorded = false;
            self.tap = None;
        }
    }

    fn check_timeouts(&mut self, cfg: &EngineConfig, out: &mut OutBuf) {
        if let Some(s) = self.session.as_ref() {
            let max =
                s.cfg.keymap.sessions.get(s.spec as usize).map(|x| x.max_duration_ms).unwrap_or(0) as u64;
            if max > 0 && self.now.saturating_sub(s.started_ms) > max {
                self.end_session(cfg, out);
            }
        }
        if let Some((_, armed)) = self.deferred.as_ref()
            && self.now.saturating_sub(*armed) > RELEASE_ALL_WATCHDOG_MS
            && let Some((op, _)) = self.deferred.take()
        {
            out.push(op);
        }
    }

    fn defer(&mut self, op: OutOp) {
        self.deferred = Some((op, self.now));
    }

    fn run_tap(&mut self, cfg: &EngineConfig, bidx: BindingIdx, out: &mut OutBuf) {
        match cfg.keymap.binding(bidx) {
            Binding::Keys { strokes, .. } => self.emit_strokes(cfg, strokes, out),
            Binding::Remap { key } => {
                let key = *key;
                self.emit_chord(cfg, Stroke { mods: OutMods::NONE, key }, true, out);
            }
            Binding::Script { script, .. } => {
                if let Some(sc) = cfg.keymap.scripts.get(*script as usize) {
                    let op = OutOp::Script(Arc::clone(sc));
                    self.emit_script(cfg, op, out);
                }
            }
            Binding::Action { call, .. } => {
                if let Some(c) = cfg.keymap.calls.get(*call as usize).copied() {
                    out.push(OutOp::Call(c));
                }
            }
            Binding::Held { session } => {
                // One full cycle: hold, tap start, release.
                if let Some(spec) = cfg.keymap.sessions.get(*session as usize) {
                    let mut want = spec.hold.union(spec.start.mods);
                    if self.os.mods().has_class(ModClass::Shift) {
                        want = want.with(ModClass::Shift, None);
                    }
                    self.emit_chord(cfg, Stroke { mods: want, key: spec.start.key }, true, out);
                }
            }
            Binding::Unsupported { notice, .. } => {
                if let Some(n) = cfg.keymap.notices.get(*notice as usize) {
                    out.push(OutOp::Notify(Arc::clone(n)));
                }
            }
            Binding::Empty | Binding::Native | Binding::Materialize { .. } | Binding::Swallow => {}
        }
    }

    // ------------------------------------------------------------------------------------------
    // Emission
    // ------------------------------------------------------------------------------------------

    /// Make the OS see exactly `s.mods + s.key` (design §4.9): release extras, press missing, tap,
    /// release what was pressed, then (optionally) restore suppressed keys still held.
    fn emit_chord(&mut self, cfg: &EngineConfig, s: Stroke, restore: bool, out: &mut OutBuf) {
        for m in self.os.mods().keys() {
            if !s.mods.accepts_key(m) {
                self.release_mod(cfg, m, out);
            }
        }
        let pressed = self.press_missing(s.mods, out);
        out.push(OutOp::Down(s.key));
        self.os.press(s.key, true);
        out.push(OutOp::Up(s.key));
        self.os.release(s.key);
        let keys: ArrayVec<Key, 8> = pressed.keys().collect();
        for m in keys.into_iter().rev() {
            out.push(OutOp::Up(m));
            self.os.release(m);
        }
        if restore {
            self.restore_suppressed(cfg, out);
        }
    }

    /// A `Keys` binding: every stroke with exact modifiers, then one restore of the suppressed
    /// keys. Restoring between strokes would flash the held modifier between them (⌘⌦ is
    /// Shift+End then Delete: Ctrl must not go down and up again in the middle).
    ///
    /// After a Win chord there is no restore: Win+V, Win+. and Win+Shift+S open a panel that takes the
    /// next keys, and the held keys coming back and going up would close it. The keys stay suppressed
    /// until another key needs them; if they are released first, Windows sees nothing. On a Mac that key
    /// is Command, which is in every shortcut.
    fn emit_strokes(&mut self, cfg: &EngineConfig, strokes: &ArrayVec<Stroke, 4>, out: &mut OutBuf) {
        let last = strokes.len().saturating_sub(1);
        for (i, s) in strokes.iter().copied().enumerate() {
            let panel = cfg.host != Os::Macos && s.mods.and_key(s.key).has(ModClass::Win);
            self.emit_chord(cfg, s, i == last && !panel, out);
        }
    }

    fn press_missing(&mut self, want: OutMods, out: &mut OutBuf) -> Mods {
        let mut pressed = Mods::NONE;
        for c in [ModClass::Win, ModClass::Ctrl, ModClass::Alt, ModClass::Shift] {
            if want.has(c) && !want.class_satisfied(c, self.os.mods()) {
                for k in want.keys_to_press(c, self.os.mods()) {
                    out.push(OutOp::Down(k));
                    self.os.press(k, true);
                    pressed.add_key(k);
                }
            }
        }
        pressed
    }

    /// Release one OS-visible modifier by injection; held native role keys become suppressed.
    fn release_mod(&mut self, cfg: &EngineConfig, m: Key, out: &mut OutBuf) {
        if self.need_mask(cfg, m, true, None) {
            self.push_mask(out);
        }
        out.push(OutOp::Up(m));
        self.os.release(m);
        let pk = cfg.below_hook.physical(m);
        if self.phys.contains(pk) && !self.stale.contains(pk) && self.is_native_role(cfg, pk) {
            self.suppressed.insert(m);
        }
    }

    /// Text and scripts never inherit held modifiers (D21): release every visible modifier, run,
    /// restore the native role keys still physically held.
    fn emit_script(&mut self, cfg: &EngineConfig, op: OutOp, out: &mut OutBuf) {
        for m in self.os.mods().keys() {
            self.release_mod(cfg, m, out);
        }
        out.push(op);
        self.os.bare = false;
        self.restore_suppressed(cfg, out);
    }

    fn restore_suppressed(&mut self, cfg: &EngineConfig, out: &mut OutBuf) {
        if self.suppressed.is_empty() {
            return;
        }
        for ok in self.suppressed.iter() {
            let pk = cfg.below_hook.physical(ok);
            if self.phys.contains(pk) && !self.stale.contains(pk) && self.is_native_role(cfg, pk) {
                out.push(OutOp::Down(ok));
                self.os.press(ok, true);
                self.os.needs_mask.insert(ok);
            }
        }
        self.suppressed.clear();
    }

    fn begin_session(&mut self, cfg: &Arc<EngineConfig>, spec_idx: u16, roles: RoleSet, out: &mut OutBuf) {
        let Some(spec) = cfg.keymap.sessions.get(spec_idx as usize) else {
            return;
        };
        // Release visible modifiers that are neither the hold nor Shift (Cmd's Right Ctrl first:
        // Windows must never see Ctrl+Alt+Tab or Ctrl+Win+Space).
        for m in self.os.mods().keys() {
            let Some((c, _)) = mod_of_key(m) else { continue };
            if c == ModClass::Shift || spec.hold.accepts_key(m) {
                continue;
            }
            let pk = cfg.below_hook.physical(m);
            if spec.release_owner || !self.is_native_role(cfg, pk) {
                self.release_mod(cfg, m, out);
            }
        }
        let hold = self.press_missing(spec.hold, out);
        self.session = Some(Session {
            cfg: Arc::clone(cfg),
            spec: spec_idx,
            owner: roles.without(Role::Shift),
            hold,
            started_ms: self.now,
        });
        let (h, start) = (spec.hold, spec.start);
        self.session_tap(cfg, h, start, out);
    }

    fn session_tap(&mut self, cfg: &EngineConfig, hold: OutMods, st: Stroke, out: &mut OutBuf) {
        let mut want = hold.union(st.mods);
        if self.os.mods().has_class(ModClass::Shift) {
            want = want.with(ModClass::Shift, None);
        }
        self.emit_chord(cfg, Stroke { mods: want, key: st.key }, false, out);
    }

    fn end_session(&mut self, cfg: &EngineConfig, out: &mut OutBuf) {
        let Some(s) = self.session.take() else { return };
        let keys: ArrayVec<Key, 8> = s.hold.keys().collect();
        for k in keys.into_iter().rev() {
            if self.os.down.contains(k) {
                if self.need_mask(cfg, k, true, None) {
                    self.push_mask(out);
                }
                out.push(OutOp::Up(k));
                self.os.release(k);
            }
        }
        self.restore_suppressed(cfg, out);
    }

    // ------------------------------------------------------------------------------------------
    // Releases and safety
    // ------------------------------------------------------------------------------------------

    /// Hard release (design §4.16): every key the OS sees down goes up (modifiers last, one mask
    /// before the first Alt/Win/Shift up while bare); every physically held key becomes stale.
    fn hard_release(&mut self, cfg: &EngineConfig, out: &mut OutBuf) {
        self.session = None;
        self.deferred = None;
        let downs = self.os.down;
        for k in downs.iter() {
            if !k.is_modifier() {
                out.push(OutOp::Up(k));
            }
        }
        let mut masked = false;
        for k in downs.iter() {
            if !k.is_modifier() {
                continue;
            }
            let class = mod_of_key(k).map(|x| x.0);
            if !masked
                && self.os.bare
                && cfg.engine.mask_engine_releases
                && matches!(class, Some(ModClass::Alt | ModClass::Win | ModClass::Shift))
            {
                out.push(OutOp::Mask);
                masked = true;
            }
            out.push(OutOp::Up(k));
        }
        self.os = OsModel::default();
        self.stale = self.phys;
        self.suppressed.clear();
        self.consumed.clear();
        self.chorded = false;
        self.tap = None;
        self.latch = [Latch::None; KEY_COUNT];
    }

    /// Foreground change: release materialized and remap outputs; roles stay held but dormant.
    fn soft_release(&mut self, cfg: &EngineConfig, out: &mut OutBuf) {
        for i in 0..KEY_COUNT {
            if let Latch::Remap(t) = self.latch[i] {
                if self.os.down.contains(t) {
                    out.push(OutOp::Up(t));
                    self.os.release(t);
                }
                self.latch[i] = Latch::Swallow;
            }
        }
        if self.session.is_none() {
            for lk in self.phys.iter() {
                if !self.is_lazy(cfg, lk) {
                    continue;
                }
                let lok = cfg.below_hook.os_key(lk);
                if self.os.down.contains(lok) && self.os.injected.contains(lok) {
                    if self.need_mask(cfg, lok, true, None) {
                        self.push_mask(out);
                    }
                    out.push(OutOp::Up(lok));
                    self.os.release(lok);
                }
            }
        }
    }

    fn is_panic(&self, cfg: &EngineConfig, k: Key) -> bool {
        cfg.safety.panic_chords.iter().any(|chord| {
            chord.last() == Some(&k) && chord[..chord.len() - 1].iter().all(|c| self.phys.contains(*c))
        })
    }

    fn panic(&mut self, cfg: &EngineConfig, out: &mut OutBuf) {
        // The trigger key is replaced by a mask tap (never disabled).
        self.push_mask(out);
        self.hard_release(cfg, out);
        let second = cfg.safety.second_press_pause
            && self.panic_last.is_some_and(|t| self.now.saturating_sub(t) <= cfg.safety.window_ms as u64);
        if second {
            self.panic_last = None;
            let before = self.run_mode();
            self.mode = if matches!(self.mode, RunMode::Paused(_)) {
                RunMode::Active
            } else {
                RunMode::Paused(pause::USER)
            };
            let after = self.run_mode();
            if before != after {
                self.emit(EngineEvent::ModeChanged(after));
            }
        } else {
            self.panic_last = Some(self.now);
            self.emit(EngineEvent::PanicReset);
        }
    }

    /// The masking rule (design §4.11), for the release of OS modifier key `ok`.
    fn need_mask(&self, cfg: &EngineConfig, ok: Key, injected: bool, phys: Option<Key>) -> bool {
        if !self.os.bare {
            return false;
        }
        let Some((c, _)) = mod_of_key(ok) else { return false };
        let o = &cfg.engine;
        let engine_made = injected || self.os.injected.contains(ok);
        if o.mask_engine_releases {
            if engine_made && matches!(c, ModClass::Alt | ModClass::Win) {
                return true; // cases 1, 3
            }
            if self.os.needs_mask.contains(ok) {
                return true; // case 2 (restored keys)
            }
        }
        if o.mask_bare_modifier_release {
            let mods = self.os.mods();
            if c == ModClass::Shift && (mods.has_class(ModClass::Ctrl) || mods.has_class(ModClass::Alt)) {
                return true; // case 4
            }
            if matches!(c, ModClass::Ctrl | ModClass::Alt) && mods.has_class(ModClass::Shift) {
                return true; // case 4
            }
            if c == ModClass::Shift && self.lazy_held_unmaterialized(cfg) {
                return true; // case 5
            }
            if matches!(c, ModClass::Win | ModClass::Shift) && phys.is_some_and(|p| self.consumed.contains(p))
            {
                return true; // case 6
            }
        }
        false
    }

    #[inline]
    fn push_mask(&mut self, out: &mut OutBuf) {
        out.push(OutOp::Mask);
        self.os.bare = false;
    }

    // ------------------------------------------------------------------------------------------
    // Role helpers
    // ------------------------------------------------------------------------------------------

    fn held_roles(&self, cfg: &EngineConfig) -> (RoleSet, SideSet) {
        let mut roles = RoleSet::EMPTY;
        let mut sides = SideSet::default();
        for k in self.phys.iter() {
            if self.stale.contains(k) {
                continue;
            }
            if let Some(rs) = cfg.keyboard.role_of(k) {
                roles = roles.with(rs.role());
                sides.insert(rs);
            }
        }
        (roles, sides)
    }

    fn role_held(&self, cfg: &EngineConfig, role: Role) -> bool {
        self.phys
            .iter()
            .any(|k| !self.stale.contains(k) && cfg.keyboard.role_of(k).is_some_and(|rs| rs.role() == role))
    }

    fn owner_held(&self, cfg: &EngineConfig, owner: RoleSet) -> bool {
        let (held, _) = self.held_roles(cfg);
        held.intersect(owner) == owner
    }

    fn is_lazy(&self, cfg: &EngineConfig, k: Key) -> bool {
        cfg.keyboard.role_of(k).is_some_and(|rs| cfg.keyboard.policy(rs.role()) == RolePolicy::Lazy)
    }

    fn is_native_role(&self, cfg: &EngineConfig, k: Key) -> bool {
        cfg.keyboard.role_of(k).is_some_and(|rs| cfg.keyboard.policy(rs.role()) == RolePolicy::Native)
    }

    fn lazy_held_unmaterialized(&self, cfg: &EngineConfig) -> bool {
        self.phys.iter().any(|k| {
            !self.stale.contains(k)
                && self.is_lazy(cfg, k)
                && !self.os.down.contains(cfg.below_hook.os_key(k))
        })
    }

    fn mark_consumed(&mut self, cfg: &EngineConfig) {
        for k in self.phys.iter() {
            if k.is_modifier() || cfg.keyboard.role_of(k).is_some() {
                self.consumed.insert(k);
            }
        }
    }
}
