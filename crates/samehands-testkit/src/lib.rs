//! samehands-testkit (dev-only): drive the real compiled configuration through the normalizer and
//! the engine, fold the output into an OS key model, and render it in a stream DSL:
//! `=` passed natively, `+X↓` injected down, `-X↑` injected up.
#![forbid(unsafe_code)]

use samehands_config::{
    AdvisoryFacts, FileKind, HostFacts, ScancodeMap, SourceFile, builtin, compile, with_builtins,
};
use samehands_core::binding::ScriptEvent;
use samehands_core::context::{AppFacts, ContextView};
use samehands_core::normalize::{KbdRaw, KeyInput, Normalized, Places, llkhf, normalize};
use samehands_core::{Control, Engine, EngineConfig, Key, KeyClass, KeySet, Os, OutBuf, OutOp};
use std::sync::Arc;

pub const NONCE: u8 = 7;

/// Compile built-in data (+ optional user text) with the default map active (or none).
pub fn config(user: Option<&str>, map_active: bool) -> Arc<EngineConfig> {
    let files = match user {
        Some(u) => with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, u)]),
        None => builtin::sources(),
    };
    let probe = compile(&files, &HostFacts::default(), &AdvisoryFacts::default(), 1, false);
    let facts = HostFacts {
        active_map: if map_active { Some(probe.keyboard.desired_map.clone()) } else { None },
        ..HostFacts::default()
    };
    compile(&files, &facts, &AdvisoryFacts::default(), 1, false).config
}

/// What a computer with `os` makes of these settings.
pub fn config_on(os: Os, user: &str) -> Arc<EngineConfig> {
    if os == Os::Windows {
        return config(Some(user), true);
    }
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, user)]);
    compile(&files, &HostFacts::on(os), &AdvisoryFacts::default(), 1, false).config
}

/// Config compiled against an explicit active map.
pub fn config_with_map(user: Option<&str>, active: Option<ScancodeMap>) -> Arc<EngineConfig> {
    let files = match user {
        Some(u) => with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, u)]),
        None => builtin::sources(),
    };
    let facts = HostFacts { active_map: active, ..HostFacts::default() };
    compile(&files, &facts, &AdvisoryFacts::default(), 1, false).config
}

/// The keyboard map these settings ask for.
pub fn config_map(user: &str) -> ScancodeMap {
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, user)]);
    compile(&files, &HostFacts::default(), &AdvisoryFacts::default(), 1, false).keyboard.desired_map
}

/// The OS key a physical key arrives as through the compiled below-hook map: what the hook sees,
/// and the key the e2e driver injects (tagged) to stand in for pressing `physical` on the keyboard.
pub fn os_key_for(cfg: &EngineConfig, physical: Key) -> Key {
    cfg.below_hook.os_key(physical)
}

/// One step of a DSL stream (see [`Harness::run`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamStep {
    /// `v` (press) or `r` (autorepeat): a physical key goes down.
    Down { key: Key, repeat: bool },
    /// `^`: a physical key goes up.
    Up { key: Key },
    /// `wait N`: advance time by N ms (no event).
    Wait(u64),
}

/// Parse a DSL stream (`v MetaLeft v KeyC ^ KeyC ^ MetaLeft`) into steps, resolving each name to a
/// [`Key`]. The e2e driver turns a scenario's stream into its tagged `SendInput` sequence through
/// this, so the goldens and the sandbox run drive the engine from one source of truth. Panics on a
/// bad token (streams are literal in tests and scenarios).
pub fn parse_stream(stream: &str) -> Vec<StreamStep> {
    let toks: Vec<&str> = stream.split_whitespace().collect();
    let mut steps = Vec::new();
    let mut i = 0;
    while i + 1 < toks.len() {
        let (op, code) = (toks[i], toks[i + 1]);
        let key = || Key::from_name(code).unwrap_or_else(|| panic!("unknown key {code}"));
        match op {
            "v" => steps.push(StreamStep::Down { key: key(), repeat: false }),
            "r" => steps.push(StreamStep::Down { key: key(), repeat: true }),
            "^" => steps.push(StreamStep::Up { key: key() }),
            "wait" => steps.push(StreamStep::Wait(code.parse::<u64>().unwrap_or(0))),
            _ => panic!("bad op {op}"),
        }
        i += 2;
    }
    steps
}

/// A short display name for an OS key.
pub fn short(k: Key) -> String {
    let c = k.code();
    let s = match c {
        "ControlLeft" => "LCtrl",
        "ControlRight" => "RCtrl",
        "ShiftLeft" => "LShift",
        "ShiftRight" => "RShift",
        "AltLeft" => "LAlt",
        "AltRight" => "RAlt",
        "MetaLeft" => "LWin",
        "MetaRight" => "RWin",
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        other => {
            if let Some(r) = other.strip_prefix("Key") {
                return r.to_string();
            }
            if let Some(r) = other.strip_prefix("Digit") {
                return r.to_string();
            }
            other
        }
    };
    s.to_string()
}

/// What the OS sees, event by event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OsEvent {
    Native { key: Key, up: bool },
    Injected { key: Key, up: bool },
    Mask,
    Unicode { unit: u16, up: bool },
    Call(String),
    Notify,
}

impl OsEvent {
    pub fn render(&self) -> String {
        match self {
            OsEvent::Native { key, up } => format!("={}{}", short(*key), if *up { "↑" } else { "↓" }),
            OsEvent::Injected { key, up: false } => format!("+{}↓", short(*key)),
            OsEvent::Injected { key, up: true } => format!("-{}↑", short(*key)),
            OsEvent::Mask => "Mask".into(),
            OsEvent::Unicode { up: false, .. } => "U↓".into(),
            OsEvent::Unicode { up: true, .. } => "U↑".into(),
            OsEvent::Call(c) => format!("Call({c})"),
            OsEvent::Notify => "Notify".into(),
        }
    }
}

/// The OS key model: keys Windows would consider down.
#[derive(Clone, Debug, Default)]
pub struct OsKeyModel {
    pub down: KeySet,
    pub log: Vec<OsEvent>,
    /// Balance of injected downs minus ups per key (QA-I2).
    pub injected_balance: std::collections::HashMap<u8, i32>,
}

impl OsKeyModel {
    fn apply(&mut self, k: Key, up: bool, injected: bool) {
        if up {
            self.down.remove(k);
        } else {
            self.down.insert(k);
        }
        if injected {
            *self.injected_balance.entry(k.0).or_default() += if up { -1 } else { 1 };
        }
    }
    pub fn render(&self) -> String {
        self.log.iter().map(|e| e.render()).collect::<Vec<_>>().join(" ")
    }
}

/// A test harness: engine + config + context + OS model.
pub struct Harness {
    pub engine: Engine,
    pub cfg: Arc<EngineConfig>,
    pub os: OsKeyModel,
    pub ctx: ContextView,
    pub t: u64,
    /// For systems without a keyboard map of their own.
    places: Places,
    out: OutBuf,
}

impl Harness {
    pub fn new(cfg: Arc<EngineConfig>) -> Harness {
        Harness {
            engine: Engine::new(Arc::clone(&cfg)),
            cfg,
            os: OsKeyModel::default(),
            ctx: ContextView::default(),
            t: 1000,
            places: Places::default(),
            out: OutBuf::new(),
        }
    }

    pub fn default_map() -> Harness {
        Harness::new(config(Some(builtin::STARTER), true))
    }

    /// A new installation on `os`.
    pub fn on(os: Os) -> Harness {
        Harness::new(config_on(os, builtin::starter(os)))
    }

    /// The default map with `option = "lazy"`: Windows sees Option only when a chord needs it.
    pub fn option_held_back() -> Harness {
        let user = format!("{}\n[keyboard.apple.policy]\noption = \"lazy\"\n", builtin::STARTER);
        Harness::new(config(Some(&user), true))
    }

    /// Put an app in front (by exe name, as the context thread would resolve it).
    pub fn focus_exe(&mut self, exe: &str, class: &str) {
        self.focus_control(exe, class, "");
    }

    /// Put an app in front with the keyboard in one of its controls (`AppFacts::focus_class`).
    pub fn focus_control(&mut self, exe: &str, class: &str, control: &str) {
        let facts = AppFacts {
            exe_name: exe.to_ascii_lowercase(),
            exe_path: format!("c:/apps/{}", exe.to_ascii_lowercase()),
            window_class: class.to_string(),
            focus_class: control.to_string(),
            elevated: false,
        };
        let (id, _mode, flags, _) = self.cfg.resolver.resolve(&facts);
        self.ctx = ContextView { id, flags, generation: self.cfg.generation };
        self.engine.on_control(Control::FocusChanged, &mut self.out);
        self.flush(None);
    }

    pub fn set_config(&mut self, cfg: Arc<EngineConfig>) {
        self.cfg = Arc::clone(&cfg);
        self.engine.on_control(Control::SetConfig(cfg), &mut self.out);
        self.flush(None);
    }

    pub fn control(&mut self, c: Control) {
        self.engine.on_control(c, &mut self.out);
        self.flush(None);
    }

    /// Press or release a *physical* key (by W3C code), as hardware would deliver it through the
    /// active map and the hook.
    pub fn phys(&mut self, code: &str, up: bool) {
        let k = Key::from_name(code).unwrap_or_else(|| panic!("unknown key {code}"));
        self.phys_key(k, up);
    }

    pub fn phys_key(&mut self, k: Key, up: bool) {
        self.t += 10;
        if self.cfg.host != Os::Windows {
            if let Some(ev) = self.places.input(k, up, self.t, &self.cfg.below_hook) {
                self.engine.on_key(ev, self.ctx, &mut self.out);
                self.flush(Some(ev));
            }
            return;
        }
        // Hardware -> Scancode Map -> hook: the OS key is what the active map produces.
        let os_key = self.cfg.below_hook.os_key(k);
        self.hook(os_key, up, 0, 0);
    }

    /// Deliver a hook event for an OS key (scan derived from the table).
    pub fn hook(&mut self, os_key: Key, up: bool, extra: u64, extra_flags: u32) {
        let scan = os_key.scan();
        let mut flags = extra_flags;
        if os_key.hook_extended() {
            flags |= llkhf::EXTENDED;
        }
        if up {
            flags |= llkhf::UP;
        }
        let raw = KbdRaw { vk: os_key.vk() as u32, scan: (scan & 0xFF) as u32, flags, extra, t_ms: self.t };
        match normalize(&raw, NONCE, &self.cfg.below_hook) {
            Normalized::Event(ev) => {
                self.engine.on_key(ev, self.ctx, &mut self.out);
                self.flush(Some(ev));
            }
            Normalized::Impossible { scan, input } => {
                self.engine.on_impossible(input, scan, &mut self.out);
                self.flush(Some(input));
            }
            Normalized::Foreign(ev) => {
                self.engine.on_foreign(ev);
                self.os.apply(ev.os_key, ev.up, false);
                self.os.log.push(OsEvent::Native { key: ev.os_key, up: ev.up });
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    fn flush(&mut self, ev: Option<KeyInput>) {
        let ops: Vec<OutOp> = self.out.drain().collect();
        for op in ops {
            match op {
                OutOp::Native => {
                    let ev = ev.expect("Native outside an event");
                    self.os.apply(ev.os_key, ev.up, false);
                    self.os.log.push(OsEvent::Native { key: ev.os_key, up: ev.up });
                }
                OutOp::Down(k) => {
                    self.os.apply(k, false, true);
                    self.os.log.push(OsEvent::Injected { key: k, up: false });
                }
                OutOp::Up(k) => {
                    self.os.apply(k, true, true);
                    self.os.log.push(OsEvent::Injected { key: k, up: true });
                }
                OutOp::Mask => self.os.log.push(OsEvent::Mask),
                OutOp::Script(s) => {
                    for e in s.events() {
                        match e {
                            ScriptEvent::Key { key, up } => {
                                self.os.apply(key, up, true);
                                self.os.log.push(OsEvent::Injected { key, up });
                            }
                            ScriptEvent::Unicode { unit, up } => {
                                self.os.log.push(OsEvent::Unicode { unit, up })
                            }
                            ScriptEvent::WaitMs(_) => {}
                        }
                    }
                }
                OutOp::Call(c) => self.os.log.push(OsEvent::Call(format!("{c:?}"))),
                OutOp::Notify(_) => self.os.log.push(OsEvent::Notify),
                OutOp::LedgerClear(_) => {}
            }
        }
    }

    /// Run a DSL stream: `v MetaLeft v KeyC ^ KeyC ^ MetaLeft` (`v` down, `^` up, `r` autorepeat).
    pub fn run(&mut self, stream: &str) -> String {
        let start = self.os.log.len();
        for step in parse_stream(stream) {
            match step {
                StreamStep::Down { key, .. } => self.phys_key(key, false),
                StreamStep::Up { key } => self.phys_key(key, true),
                StreamStep::Wait(ms) => self.t += ms,
            }
        }
        self.os.log[start..].iter().map(|e| e.render()).collect::<Vec<_>>().join(" ")
    }

    /// Press `keys` in order and let go of them in reverse: the chords the app in front gets, as its
    /// system names them ("Ctrl+Shift+C"), and "Call(..)" for what Same Hands does itself.
    pub fn chord(&mut self, keys: &[&str]) -> Vec<String> {
        let start = self.os.log.len();
        for k in keys {
            self.phys(k, false);
        }
        for k in keys.iter().rev() {
            self.phys(k, true);
        }
        let (mut held, mut out) = (KeySet::default(), Vec::new());
        let (alt, system_key) = match self.cfg.host {
            Os::Windows => ("Alt+", "Win+"),
            Os::Linux => ("Alt+", "Super+"),
            Os::Macos => ("Opt+", "Cmd+"),
        };
        for e in &self.os.log[start..] {
            let (key, up) = match e {
                OsEvent::Native { key, up } | OsEvent::Injected { key, up } => (*key, *up),
                OsEvent::Call(_) => {
                    out.push(e.render());
                    continue;
                }
                _ => continue,
            };
            if key.class() != KeyClass::Modifier {
                if !up {
                    let mods = [
                        ("Ctrl+", [Key::ControlLeft, Key::ControlRight]),
                        (alt, [Key::AltLeft, Key::AltRight]),
                        ("Shift+", [Key::ShiftLeft, Key::ShiftRight]),
                        (system_key, [Key::MetaLeft, Key::MetaRight]),
                    ];
                    let mods = mods.iter().filter(|(_, k)| k.iter().any(|k| held.contains(*k)));
                    out.push(mods.map(|(name, _)| *name).collect::<String>() + &short(key));
                }
            } else if up {
                held.remove(key);
            } else {
                held.insert(key);
            }
        }
        out
    }

    /// QA-I1: nothing is down at the OS.
    pub fn assert_all_up(&self) {
        let down: Vec<String> = self.os.down.iter().map(short).collect();
        assert!(down.is_empty(), "keys still down at the OS: {down:?}\nlog: {}", self.os.render());
    }

    /// QA-I2: every injected down was followed by an injected or native up.
    pub fn assert_engine_model_matches(&self) {
        assert_eq!(self.engine.os_down(), self.os.down, "engine's OS model drifted from the folded output");
    }
}
