//! The engine's binding vocabulary (design §4.8), scripts, calls and held sessions (§4.10).
//! Everything here is produced at compile time by `samehands-config`; the hook path only reads it.

use crate::chord::Os;
use crate::key::Key;
use crate::mods::OutMods;
use arrayvec::ArrayVec;

/// One output stroke: exact modifiers + one key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Stroke {
    pub mods: OutMods,
    pub key: Key,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Repeat {
    /// Replay once per OS autorepeat.
    #[default]
    Native,
    /// Fire once per press (quit, lock, sessions).
    Once,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum FireOn {
    #[default]
    Press,
    /// Fire when every key is up (lock, sleep), with a watchdog.
    ReleaseAll,
}

/// Index into `CompiledKeymap::scripts` / `calls` / `notices` / `sessions`.
pub type PoolIdx = u16;

/// A lowered binding: everything the hook path can execute.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Binding {
    /// No binding: the context fallback applies.
    Empty,
    /// Pass the physical events (Identity, or passthrough with every held role Native).
    Native,
    /// Passthrough while a lazy role is held: press the held lazy roles' host modifiers (or, with
    /// `exact`, exactly these modifiers), then pass the key.
    Materialize { exact: Option<OutMods> },
    /// Swallow.
    Swallow,
    /// Hold-style 1:1 remap, released with the trigger's own up (F17 -> VolumeDown).
    Remap { key: Key },
    /// Up to 4 taps through `emit_chord` with exact modifiers.
    Keys { strokes: ArrayVec<Stroke, 4>, repeat: Repeat },
    /// Text or a macro (typed with every held modifier released; may wait).
    Script { script: PoolIdx, repeat: Repeat, fire_on: FireOn },
    /// A held-modifier session (Cmd+Tab, Cmd+Space).
    Held { session: PoolIdx },
    /// An API call on the action thread.
    Action { call: PoolIdx, repeat: Repeat, fire_on: FireOn },
    /// No implementation on this host: notify (and swallow unless `pass`).
    Unsupported { notice: PoolIdx, pass: bool },
}

impl Binding {
    pub fn is_empty(&self) -> bool {
        matches!(self, Binding::Empty)
    }
}

/// A script step. Chord steps are native to the host.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum ScriptStep {
    Tap(Stroke),
    /// UTF-16 units; `\n` is an Enter tap and `\t` a Tab tap, never U+000A / U+0009.
    Text(Vec<u16>),
    WaitMs(u32),
}

#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Script {
    pub steps: Vec<ScriptStep>,
}

/// One event a script produces when it is injected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScriptEvent {
    Key { key: Key, up: bool },
    Unicode { unit: u16, up: bool },
    WaitMs(u32),
}

impl Script {
    /// Expand into injectable events. Every script runs with no modifier visible (the engine
    /// releases held modifiers first), so a tap presses exactly its own modifiers.
    pub fn events(&self) -> impl Iterator<Item = ScriptEvent> + '_ {
        self.steps.iter().flat_map(step_events)
    }

    /// Number of key/unicode events (waits excluded): the sequence numbers the script consumes.
    pub fn event_count(&self) -> u32 {
        self.events().filter(|e| !matches!(e, ScriptEvent::WaitMs(_))).count() as u32
    }

    pub fn total_wait_ms(&self) -> u32 {
        self.steps.iter().map(|s| if let ScriptStep::WaitMs(w) = s { *w } else { 0 }).sum()
    }

    pub fn text_units(&self) -> usize {
        self.steps.iter().map(|s| if let ScriptStep::Text(t) = s { t.len() } else { 0 }).sum()
    }
}

fn step_events(step: &ScriptStep) -> Box<dyn Iterator<Item = ScriptEvent> + '_> {
    match step {
        ScriptStep::Tap(stroke) => {
            let mods: ArrayVec<Key, 8> = mods_to_press(stroke.mods).collect();
            let downs = mods.clone().into_iter().map(|k| ScriptEvent::Key { key: k, up: false });
            let ups = mods.into_iter().rev().map(|k| ScriptEvent::Key { key: k, up: true });
            Box::new(
                downs
                    .chain([
                        ScriptEvent::Key { key: stroke.key, up: false },
                        ScriptEvent::Key { key: stroke.key, up: true },
                    ])
                    .chain(ups),
            )
        }
        ScriptStep::Text(units) => Box::new(units.iter().flat_map(|&u| {
            let tap = |key: Key| [ScriptEvent::Key { key, up: false }, ScriptEvent::Key { key, up: true }];
            match u {
                0x0A => tap(Key::Enter),
                0x09 => tap(Key::Tab),
                _ => {
                    [ScriptEvent::Unicode { unit: u, up: false }, ScriptEvent::Unicode { unit: u, up: true }]
                }
            }
        })),
        ScriptStep::WaitMs(ms) => Box::new(core::iter::once(ScriptEvent::WaitMs(*ms))),
    }
}

/// The keys pressed for an output modifier requirement when nothing is visible (left side unless sided).
pub fn mods_to_press(m: OutMods) -> impl Iterator<Item = Key> {
    use crate::mods::{ModClass, Mods};
    let mut keys: ArrayVec<Key, 8> = ArrayVec::new();
    for c in [ModClass::Win, ModClass::Ctrl, ModClass::Alt, ModClass::Shift] {
        if m.has(c) {
            for k in m.keys_to_press(c, Mods::NONE) {
                keys.push(k);
            }
        }
    }
    keys.into_iter()
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SysCmd {
    Minimize,
    MaximizeToggle,
    /// The window fills the screen and has no title bar, like a Mac's (a desktop program can do that to
    /// any window on Linux, and to none on Windows).
    FullscreenToggle,
    Close,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SameHandsOp {
    PauseToggle,
    Reload,
    ResetKeyboard,
    ShowStatus,
}

/// Runtime calls executed on the action thread (design §6.2). An impl names one with
/// `builtin = "<name>"` and its `args`: [`Call::BUILTINS`] lists every name and
/// [`Call::from_builtin`] lowers it.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Call {
    Lock,
    Syscommand(SysCmd),
    EnsureNumLock,
    SameHands(SameHandsOp),
    /// No builtin produces it yet: `sleep` joins [`Call::BUILTINS`] only if spike K7 fails (D29),
    /// and until then the action thread only logs it.
    Sleep,
    /// Operations on every window of the front app (Mac ⌘Q, ⌥⌘W, ⌘H, ⌥⌘H, ⌥⌘M, ⌘`).
    App(AppOp),
    /// `task_manager`: open the desktop's list of running programs, which has no keys of its own there.
    TaskManager,
}

/// App-level window operations (the design's M2 "jobs", done synchronously on the action thread).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum AppOp {
    /// `quit_app`: close every window of the front app (⌘Q).
    Quit,
    /// `close_app_windows`: close every window of the front app (⌥⌘W).
    CloseWindows,
    /// `hide_app`: minimize every window of the front app (⌘H).
    Hide,
    /// `hide_others`: minimize every other app's windows (⌥⌘H).
    HideOthers,
    /// `minimize_app_windows`: minimize every window of the front app (⌥⌘M).
    MinimizeWindows,
    /// `cycle_app_windows`: bring the front app's next window forward (⌘`; reversed: ⇧⌘`).
    CycleWindows { reverse: bool },
}

/// The `args` of a `builtin` impl that lowering reads (`args = { command, op, reverse }`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct BuiltinArgs<'a> {
    /// `syscommand`: `minimize`, `maximize_toggle`, `fullscreen_toggle` or `close`.
    pub command: Option<&'a str>,
    /// `samehands`: `pause_toggle`, `reload`, `reset_keyboard` or `show_status`.
    pub op: Option<&'a str>,
    /// `cycle_app_windows`: bring the previous window forward instead of the next one.
    pub reverse: bool,
}

/// Why a `builtin = "<name>"` does not lower to a [`Call`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BuiltinError {
    /// The name is not in [`Call::BUILTINS`].
    Unknown,
    /// `args.<key>` is missing or is not one of `values`.
    Arg { key: &'static str, values: &'static [&'static str] },
}

const SYSCOMMANDS: &[&str] = &["minimize", "maximize_toggle", "fullscreen_toggle", "close"];
const SAMEHANDS_OPS: &[&str] = &["pause_toggle", "reload", "reset_keyboard", "show_status"];

impl Call {
    /// Every `builtin = "<name>"` an impl may name (config-spec §9.2), with whether user and
    /// machine files may name it too (`false`: the built-in catalog only). This is the one list
    /// of builtin names: the compiler looks up every impl's name here and lowers it with
    /// [`Call::from_builtin`], and the tests below check that every entry lowers to a call and
    /// that no other name does. Not listed: `notify` and `run_script` are not calls (an
    /// `unsupported = "notify"` impl lowers to `Binding::Unsupported`, `seq` and `text` lower to
    /// `Binding::Script`), and `sleep` joins only if spike K7 fails (D29).
    pub const BUILTINS: &'static [(&'static str, bool)] = &[
        ("lock", true),
        ("syscommand", true),
        ("ensure_num_lock", true),
        ("samehands", true),
        ("quit_app", true),
        ("close_app_windows", true),
        ("hide_app", true),
        ("hide_others", true),
        ("minimize_app_windows", true),
        ("cycle_app_windows", true),
        ("task_manager", true),
    ];

    /// Whether the program on `host` can do it.
    pub fn works_on(self, host: Os) -> bool {
        match self {
            Call::SameHands(_) => true,
            Call::TaskManager | Call::Syscommand(SysCmd::FullscreenToggle) => host == Os::Linux,
            // The Mac has keys for all of it.
            _ => host != Os::Macos,
        }
    }

    /// `Some(user_callable)` for a name in [`Call::BUILTINS`], `None` for any other name.
    pub fn builtin_user_callable(name: &str) -> Option<bool> {
        Self::BUILTINS.iter().find(|(n, _)| *n == name).map(|&(_, user)| user)
    }

    /// Lower `builtin = "<name>"` with its `args`. Only names listed in [`Call::BUILTINS`] lower.
    pub fn from_builtin(name: &str, args: BuiltinArgs<'_>) -> Result<Call, BuiltinError> {
        if Self::builtin_user_callable(name).is_none() {
            return Err(BuiltinError::Unknown);
        }
        Ok(match name {
            "lock" => Call::Lock,
            "syscommand" => Call::Syscommand(match args.command {
                Some("minimize") => SysCmd::Minimize,
                Some("maximize_toggle") => SysCmd::MaximizeToggle,
                Some("fullscreen_toggle") => SysCmd::FullscreenToggle,
                Some("close") => SysCmd::Close,
                _ => return Err(BuiltinError::Arg { key: "command", values: SYSCOMMANDS }),
            }),
            "ensure_num_lock" => Call::EnsureNumLock,
            "samehands" => Call::SameHands(match args.op {
                Some("pause_toggle") => SameHandsOp::PauseToggle,
                Some("reload") => SameHandsOp::Reload,
                Some("reset_keyboard") => SameHandsOp::ResetKeyboard,
                Some("show_status") => SameHandsOp::ShowStatus,
                _ => return Err(BuiltinError::Arg { key: "op", values: SAMEHANDS_OPS }),
            }),
            "quit_app" => Call::App(AppOp::Quit),
            "close_app_windows" => Call::App(AppOp::CloseWindows),
            "hide_app" => Call::App(AppOp::Hide),
            "hide_others" => Call::App(AppOp::HideOthers),
            "minimize_app_windows" => Call::App(AppOp::MinimizeWindows),
            "cycle_app_windows" => Call::App(AppOp::CycleWindows { reverse: args.reverse }),
            "task_manager" => Call::TaskManager,
            // A listed name without an arm here fails `every_builtin_lowers_to_a_call`.
            _ => return Err(BuiltinError::Unknown),
        })
    }
}

/// What a listed key does inside a held session.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum SessionKey {
    /// Tap this stroke with the hold modifiers.
    Tap(Stroke),
    /// Tap, then end the session.
    TapEnd(Stroke),
    /// Tap this stroke once with the hold modifiers; autorepeat while the key is held taps nothing
    /// more. For keys that act on the highlighted item (Delete closes a window in the switcher).
    TapOnce(Stroke),
    /// End the session (the key itself is consumed).
    End,
    /// Pass the physical key natively (with the hold modifiers visible).
    Pass,
    /// Consume the key (down, repeats and up) and keep the session open; nothing reaches Windows.
    Swallow,
}

/// A held-modifier session (data: `data/catalog/sessions.toml`).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct SessionSpec {
    pub name: String,
    /// Modifiers held at the OS for the session's lifetime (Alt for alt_tab, Win for win_space).
    pub hold: OutMods,
    /// First tap; native Shift held makes it the reversed form.
    pub start: Stroke,
    pub keys: ArrayVec<(Key, SessionKey), 12>,
    /// Release the trigger's OS-visible modifiers first (Cmd's Right Ctrl: never Ctrl+Alt+Tab).
    pub release_owner: bool,
    /// Mask a bare Shift tap inside the session.
    pub mask_bare_shift: bool,
    pub max_duration_ms: u32,
}

impl SessionSpec {
    pub fn key(&self, k: Key) -> Option<SessionKey> {
        self.keys.iter().find(|(kk, _)| *kk == k).map(|(_, v)| *v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::ModClass;

    #[test]
    fn script_events_text_and_taps() {
        let s = Script {
            steps: vec![
                ScriptStep::Text("a\nb".encode_utf16().collect()),
                ScriptStep::Tap(Stroke { mods: OutMods::NONE.with(ModClass::Ctrl, None), key: Key::KeyV }),
                ScriptStep::WaitMs(10),
            ],
        };
        let ev: Vec<_> = s.events().collect();
        assert_eq!(ev[0], ScriptEvent::Unicode { unit: 'a' as u16, up: false });
        assert_eq!(ev[2], ScriptEvent::Key { key: Key::Enter, up: false });
        assert_eq!(ev[6], ScriptEvent::Key { key: Key::ControlLeft, up: false });
        assert_eq!(ev[9], ScriptEvent::Key { key: Key::ControlLeft, up: true });
        assert_eq!(ev[10], ScriptEvent::WaitMs(10));
        assert_eq!(s.event_count(), 10);
    }

    /// Every call the builtin table produces: each entry lowered with each value its `args` take.
    fn lower_every_builtin() -> Vec<(&'static str, Call)> {
        let mut out = Vec::new();
        for &(name, _) in Call::BUILTINS {
            let plain = BuiltinArgs::default();
            match Call::from_builtin(name, plain) {
                Ok(call) => {
                    out.push((name, call));
                    // The one optional argument (`cycle_app_windows`); other builtins ignore it.
                    let reversed = Call::from_builtin(name, BuiltinArgs { reverse: true, ..plain });
                    match reversed {
                        Ok(r) if r != call => out.push((name, r)),
                        Ok(_) => {}
                        Err(e) => panic!("`{name}` with args.reverse = true: {e:?}"),
                    }
                }
                Err(BuiltinError::Arg { key, values }) => {
                    assert!(!values.is_empty(), "`{name}`: args.{key} lists no values");
                    for &v in values {
                        let args = match key {
                            "command" => BuiltinArgs { command: Some(v), ..plain },
                            "op" => BuiltinArgs { op: Some(v), ..plain },
                            other => panic!("`{name}` asks for args.{other}, which BuiltinArgs lacks"),
                        };
                        match Call::from_builtin(name, args) {
                            Ok(call) => out.push((name, call)),
                            Err(e) => panic!("`{name}` with args.{key} = \"{v}\": {e:?}"),
                        }
                    }
                }
                Err(BuiltinError::Unknown) => {
                    panic!("`{name}` is listed in Call::BUILTINS but does not lower to a Call")
                }
            }
        }
        out
    }

    #[test]
    fn every_builtin_lowers_to_a_call() {
        let lowered = lower_every_builtin();
        for &(name, _) in Call::BUILTINS {
            assert!(lowered.iter().any(|(n, _)| *n == name), "`{name}` lowers to no call");
        }
        // Distinct names and argument values give distinct calls (no arm copied by mistake).
        for (i, (n, c)) in lowered.iter().enumerate() {
            for (m, d) in &lowered[i + 1..] {
                assert_ne!(c, d, "`{n}` and `{m}` lower to the same call");
            }
        }
        assert!(lowered.contains(&("cycle_app_windows", Call::App(AppOp::CycleWindows { reverse: true }))));
        assert!(lowered.contains(&("syscommand", Call::Syscommand(SysCmd::MaximizeToggle))));
        assert!(lowered.contains(&("samehands", Call::SameHands(SameHandsOp::Reload))));
    }

    #[test]
    fn only_listed_builtins_lower() {
        // Names config-spec §9.2 mentions that are not calls in this build, near misses and other
        // spellings of listed names.
        for name in ["notify", "run_script", "sleep", "minimise_app_windows", "Lock", "quit-app", "lock ", ""]
        {
            assert_eq!(Call::builtin_user_callable(name), None, "{name}");
            assert_eq!(
                Call::from_builtin(name, BuiltinArgs::default()),
                Err(BuiltinError::Unknown),
                "{name}"
            );
        }
    }

    #[test]
    fn builtin_names_are_unique_snake_case() {
        for (i, &(name, _)) in Call::BUILTINS.iter().enumerate() {
            assert!(!name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'), "{name}");
            assert!(Call::BUILTINS[i + 1..].iter().all(|(n, _)| *n != name), "`{name}` is listed twice");
        }
    }

    #[test]
    fn builtin_args_are_checked() {
        let none = BuiltinArgs::default();
        let command_err = Err(BuiltinError::Arg { key: "command", values: SYSCOMMANDS });
        assert_eq!(Call::from_builtin("syscommand", none), command_err);
        assert_eq!(
            Call::from_builtin("syscommand", BuiltinArgs { command: Some("maximise"), ..none }),
            command_err
        );
        let op_err = Err(BuiltinError::Arg { key: "op", values: SAMEHANDS_OPS });
        assert_eq!(Call::from_builtin("samehands", none), op_err);
        assert_eq!(Call::from_builtin("samehands", BuiltinArgs { op: Some("quit"), ..none }), op_err);
        // An argument a builtin does not read changes nothing.
        assert_eq!(Call::from_builtin("lock", BuiltinArgs { op: Some("reload"), ..none }), Ok(Call::Lock));
        assert_eq!(
            Call::from_builtin("cycle_app_windows", none),
            Ok(Call::App(AppOp::CycleWindows { reverse: false }))
        );
    }
}
