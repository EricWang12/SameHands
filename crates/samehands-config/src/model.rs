//! The typed model of one configuration file (compile stages 2-4), before layers are merged.

use samehands_core::binding::{FireOn, Repeat};
use samehands_core::context::Matcher;
use samehands_core::keymap::ContextMode;
use samehands_core::mods::OutMods;
use samehands_core::role::RoleSide;
use samehands_core::{Convention, Key, Os, OutChord, RoleSet, Trigger};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum FileKind {
    Builtin,
    User,
    Machine,
    Local,
}

impl FileKind {
    pub fn layer(self) -> u8 {
        match self {
            FileKind::Builtin => 0,
            FileKind::User => 3,
            FileKind::Machine => 4,
            FileKind::Local => 0,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            FileKind::Builtin => "builtin",
            FileKind::User => "user",
            FileKind::Machine => "machine",
            FileKind::Local => "local",
        }
    }
}

/// One input file.
#[derive(Clone, Debug)]
pub struct SourceFile {
    pub name: String,
    pub kind: FileKind,
    pub text: String,
}

impl SourceFile {
    pub fn new(name: impl Into<String>, kind: FileKind, text: impl Into<String>) -> SourceFile {
        SourceFile { name: name.into(), kind, text: text.into() }
    }
}

/// What was written for each operating system.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PerOs<T>([Option<T>; Os::ALL.len()]);

impl<T> Default for PerOs<T> {
    fn default() -> Self {
        PerOs([const { None }; Os::ALL.len()])
    }
}

impl<T> PerOs<T> {
    pub fn get(&self, os: Os) -> Option<&T> {
        self.0[os as usize].as_ref()
    }
    pub fn set(&mut self, os: Os, v: Option<T>) {
        self.0[os as usize] = v;
    }
    /// In the order of [`Os::ALL`].
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.0.iter().flatten()
    }
    /// Take over what `other` says; the rest stays.
    pub fn overlay(&mut self, other: &PerOs<T>)
    where
        T: Clone,
    {
        for (mine, theirs) in self.0.iter_mut().zip(&other.0) {
            if theirs.is_some() {
                mine.clone_from(theirs);
            }
        }
    }
}

/// Where something was written.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Origin {
    pub file: usize,
    pub line: u32,
    pub col: u32,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Scope {
    Global,
    Group(String),
    App(String),
}

impl Scope {
    pub fn describe(&self) -> String {
        match self {
            Scope::Global => "global".into(),
            Scope::Group(g) => format!("group:{g}"),
            Scope::App(a) => format!("app:{a}"),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SeqStep {
    Chord(OutChord),
    Action(String),
    Text(String),
    Wait(u32),
}

/// The value form of a binding (exactly one).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum BindValue {
    Action {
        id: String,
    },
    Unbind,
    Block,
    Passthrough,
    Send(OutChord),
    Seq(Vec<SeqStep>),
    Text(String),
    /// `menu` (macOS only), `launch`/`open`/`run` (M2): never a candidate in M1.
    Inert(&'static str),
}

/// Whether text can be typed as such. A virtual keyboard on Linux has keys only, and what each of them
/// types is up to the layout of the desktop.
fn types_text(host: Os) -> bool {
    host != Os::Linux
}

/// The steps on `host`, if every one of them works there: half a macro would be worse than none.
pub(crate) fn seq_on(steps: &[SeqStep], host: Os) -> Option<Vec<SeqStep>> {
    let step = |s: &SeqStep| match s {
        SeqStep::Chord(c) => c.on(host).map(SeqStep::Chord),
        SeqStep::Text(_) if !types_text(host) => None,
        other => Some(other.clone()),
    };
    steps.iter().map(step).collect()
}

impl BindValue {
    /// The value on `host`; `None`: its keys are for another system, or it types text where that cannot be.
    pub fn on(&self, host: Os) -> Option<BindValue> {
        match self {
            BindValue::Text(_) if !types_text(host) => None,
            BindValue::Send(c) => c.on(host).map(BindValue::Send),
            BindValue::Seq(steps) => seq_on(steps, host).map(BindValue::Seq),
            other => Some(other.clone()),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct OnOs {
    pub trigger: Option<Trigger>,
    pub value: Option<BindValue>,
    pub disabled: bool,
}

#[derive(Clone, Debug)]
pub struct BindEntry {
    pub origin: Origin,
    pub layer: u8,
    pub builtin: bool,
    pub ordinal: u32,
    pub scope: Scope,
    pub trigger: Trigger,
    pub value: BindValue,
    pub only: Option<Vec<Os>>,
    pub on: PerOs<OnOs>,
    pub enabled: bool,
    pub tags: Vec<String>,
    pub id: Option<String>,
    /// Why the row is there, in the words the settings app shows.
    pub note: Option<String>,
    pub protect: bool,
    pub repeat: Option<Repeat>,
    pub unsafe_ok: bool,
    /// Disabled at parse time (diagnostic already emitted): never a candidate.
    pub disabled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlotPolicy {
    Translate,
    Passthrough,
    Block,
    Notify,
    /// Exactly these modifiers of the named system.
    Materialize(Os, OutMods),
}

impl SlotPolicy {
    pub fn describe(&self) -> String {
        match self {
            SlotPolicy::Translate => "translate".into(),
            SlotPolicy::Passthrough => "passthrough".into(),
            SlotPolicy::Block => "block".into(),
            SlotPolicy::Notify => "notify".into(),
            SlotPolicy::Materialize(os, m) => {
                format!("materialize {}:{}", os.name(), m.spelled(*os).trim_end_matches('+'))
            }
        }
    }
}

/// Per-slot unbound policies (`[profile.unbound]`, group/app `unbound`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlotPolicies {
    pub cmd: Option<SlotPolicy>,
    pub opt: Option<SlotPolicy>,
    pub ctrl: Option<SlotPolicy>,
    pub fn_: Option<SlotPolicy>,
    pub win: Option<SlotPolicy>,
    pub ambiguous: Option<SlotPolicy>,
    /// For exactly these modifiers together (`"shift+cmd"`), before any of the above.
    pub combos: Vec<(RoleSet, SlotPolicy)>,
}

impl SlotPolicies {
    pub fn overlay(&mut self, o: &SlotPolicies) {
        macro_rules! ov {
            ($f:ident) => {
                if o.$f.is_some() {
                    self.$f = o.$f;
                }
            };
        }
        ov!(cmd);
        ov!(opt);
        ov!(ctrl);
        ov!(fn_);
        ov!(win);
        ov!(ambiguous);
        self.combos.retain(|(mine, _)| o.combo(*mine).is_none());
        self.combos.extend(&o.combos);
    }

    pub fn combo(&self, held: RoleSet) -> Option<SlotPolicy> {
        self.combos.iter().rfind(|(roles, _)| *roles == held).map(|(_, p)| *p)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ImplForm {
    Chord(OutChord),
    Seq(Vec<SeqStep>),
    Builtin {
        name: String,
        command: Option<String>,
        op: Option<String>,
        /// `cycle_app_windows`: `args = { reverse = true }`.
        reverse: bool,
    },
    Session(String),
    /// `notify` | `block` | `passthrough` | an action id.
    Unsupported(String),
    /// `symbolic_hotkey`: a shortcut of the Mac by the number that its settings give it.
    HotKey(i64),
    /// A form that cannot run on this host (`os_setting`, a chord with the Mac's Fn key, a key that no Mac has).
    HostOnly(&'static str),
    /// `launch`/`uri`: M2.
    Later,
}

/// How closely an impl reproduces the Mac behaviour (config-spec §3.9); ordered from the most
/// faithful to the least.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub enum Fidelity {
    /// The default for an impl that declares none.
    #[default]
    Exact,
    Close,
    Approximate,
}

impl Fidelity {
    pub const ALL: [Fidelity; 3] = [Fidelity::Exact, Fidelity::Close, Fidelity::Approximate];

    /// The spelling in `fidelity = "<name>"` and in `explain`.
    pub fn name(self) -> &'static str {
        match self {
            Fidelity::Exact => "exact",
            Fidelity::Close => "close",
            Fidelity::Approximate => "approximate",
        }
    }

    pub fn from_name(s: &str) -> Option<Fidelity> {
        Fidelity::ALL.into_iter().find(|f| f.name() == s)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ImplDef {
    pub form: ImplForm,
    /// As written; `None` counts as [`Fidelity::Exact`].
    pub fidelity: Option<Fidelity>,
    pub origin: Origin,
    pub layer: u8,
}

#[derive(Clone, Debug)]
pub struct ScopedImpl {
    pub scope: Scope,
    pub imp: PerOs<ImplDef>,
    pub origin: Origin,
    pub layer: u8,
}

#[derive(Clone, Debug, Default)]
pub struct ActionPart {
    pub id: String,
    pub origin: Origin,
    pub layer: u8,
    pub title: Option<String>,
    pub category: Option<String>,
    /// `repeat` kind -> native autorepeat.
    pub kind_repeat: Option<bool>,
    pub kind_modal: Option<bool>,
    pub fire_on: Option<FireOn>,
    pub applies_gui: Option<bool>,
    pub imp: PerOs<ImplDef>,
    pub scoped: Vec<ScopedImpl>,
    pub app: Option<String>,
    pub aliases: Vec<String>,
    pub terminal_safe: bool,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SessionKeyDef {
    Tap(OutChord),
    TapEnd(OutChord),
    TapOnce(OutChord),
    End,
    Pass,
    Swallow,
    Remove,
}

#[derive(Clone, Debug, Default)]
pub struct SessionPart {
    pub name: String,
    pub origin: Origin,
    pub os: Option<Os>,
    pub hold: Option<OutMods>,
    pub start: Option<OutChord>,
    pub release_owner: Option<bool>,
    pub mask_bare_shift: Option<bool>,
    pub max_duration_ms: Option<u32>,
    pub keys: Vec<(Key, SessionKeyDef)>,
}

#[derive(Clone, Debug, Default)]
pub struct GroupPart {
    pub id: String,
    pub origin: Origin,
    pub title: Option<String>,
    pub priority: Option<i64>,
    pub mode: Option<ContextMode>,
    pub traits: Option<Vec<String>>,
    pub add: Vec<String>,
    pub exclude: Vec<String>,
    pub matchers: PerOs<Vec<Matcher>>,
    pub unbound: SlotPolicies,
}

#[derive(Clone, Debug, Default)]
pub struct AppPart {
    pub id: String,
    pub origin: Origin,
    pub name: Option<String>,
    /// `false`: as if nobody had described this app.
    pub enabled: Option<bool>,
    pub groups: Vec<String>,
    pub mode: Option<ContextMode>,
    pub matchers: PerOs<Vec<Matcher>>,
    pub unbound: SlotPolicies,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RemapTarget {
    To(Key),
    Disabled,
    /// `P = "P"`: remove a lower layer's entry.
    Clear,
}

#[derive(Clone, Debug, Default)]
pub struct KeyboardPart {
    pub id: String,
    pub origin: Origin,
    pub name: Option<String>,
    pub windows_key: Option<(Vec<Key>, Origin)>,
    pub below_hook_off: Option<bool>,
    /// With Mac shortcuts: key -> the part it plays (None = "none"), unsafe_ok.
    pub roles_mac: Vec<(Key, Option<RoleSide>, bool, Origin)>,
    /// With Windows shortcuts: key -> the Windows key it is (None = "none": itself), unsafe_ok.
    pub roles_win: Vec<(Key, Option<RoleSide>, bool, Origin)>,
    pub option_native: Option<bool>,
    pub tap_timeout_ms: Option<u32>,
    pub cmd_scan_left: Option<bool>,
    pub remap: Vec<(Key, RemapTarget, bool, Origin)>,
    pub invisible: PerOs<Vec<Key>>,
}

impl KeyboardPart {
    /// The roles that count with these shortcuts.
    pub fn roles(&self, habits: Convention) -> &[(Key, Option<RoleSide>, bool, Origin)] {
        match habits {
            Convention::Mac => &self.roles_mac,
            Convention::Win => &self.roles_win,
        }
    }
}

/// `[device."1a2b:3c4d"]`: one keyboard, where `[keyboard.<id>]` is a kind of keyboard.
#[derive(Clone, Debug)]
pub struct DevicePart {
    /// As the system names it; the same in another port and after a restart.
    pub id: String,
    pub enabled: Option<bool>,
    pub origin: Origin,
}

#[derive(Clone, Debug, Default)]
pub struct SettingsPart {
    pub keys_position: Option<bool>,
    pub degraded_notice: Option<String>,
    pub macro_max_steps: Option<u32>,
    pub macro_max_text: Option<u32>,
    pub macro_max_wait_ms: Option<u32>,
    pub macro_max_duration_ms: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct EnginePart {
    pub mask_vk: Option<(u8, Origin)>,
    pub option_tap_alt: Option<bool>,
    pub mask_engine_releases: Option<(bool, Origin)>,
    pub mask_bare_modifier_release: Option<(bool, Origin)>,
    pub foreign_injected_pass: Option<bool>,
    pub powertoys_kbm_active: Option<bool>,
    pub echo_timeout_min_ms: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct SafetyPart {
    pub panic_chords: Option<(Vec<Vec<Key>>, Origin)>,
    pub second_press_pause: Option<bool>,
    pub window_ms: Option<u32>,
    pub allow_no_panic_chord: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct ReservedRow {
    pub id: String,
    pub level: String,
    /// Host-native pattern; `key` None = any key (`*`).
    pub mods: OutMods,
    pub key: Option<Key>,
    pub extra_any: bool,
    pub when_host: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, Default)]
pub struct ProfilePart {
    /// Whose shortcuts the user is used to.
    pub shortcuts: Option<Convention>,
    pub keyboard: Option<String>,
    pub disable_tags: Option<Vec<String>>,
    pub unbound: SlotPolicies,
}

/// Everything parsed from one file.
#[derive(Clone, Debug)]
pub struct FileModel {
    pub file: usize,
    pub kind: FileKind,
    pub rejected: bool,
    pub convention: Convention,
    pub output_os: Os,
    pub bindings_disabled: bool,
    pub profile: ProfilePart,
    pub settings: SettingsPart,
    pub engine: PerOs<EnginePart>,
    pub safety: SafetyPart,
    pub keyboards: Vec<KeyboardPart>,
    pub devices: Vec<DevicePart>,
    pub bindings: Vec<BindEntry>,
    pub groups: Vec<GroupPart>,
    pub apps: Vec<AppPart>,
    pub actions: Vec<ActionPart>,
    pub sessions: Vec<SessionPart>,
    pub rows_enable: Vec<(String, Origin)>,
    pub rows_disable: Vec<(String, Origin)>,
    pub reserved: Vec<ReservedRow>,
    pub unassigned_vks: Option<Vec<u8>>,
    /// Local-state keys (`machine.toml`).
    pub overlay: Option<String>,
    pub config_root: Option<String>,
}

impl FileModel {
    /// Whether what it says about keys without a row counts for these shortcuts. Each built-in profile
    /// speaks for its own; the user's file always counts.
    pub fn is_for(&self, habits: Convention) -> bool {
        self.kind != FileKind::Builtin || self.convention == habits
    }

    /// The apps it says something about on `os`. The built-in data knows some only on other systems, and
    /// here a program of that name may be another one. The user's file always counts.
    pub fn apps_on(&self, os: Os) -> impl DoubleEndedIterator<Item = &AppPart> {
        let known = move |a: &&AppPart| a.matchers.get(os).is_some_and(|m| !m.is_empty());
        self.apps.iter().filter(move |a| self.kind != FileKind::Builtin || known(a))
    }

    pub fn empty(file: usize, kind: FileKind) -> FileModel {
        FileModel {
            file,
            kind,
            rejected: false,
            convention: Convention::Mac,
            output_os: Os::Macos,
            bindings_disabled: false,
            profile: ProfilePart::default(),
            settings: SettingsPart::default(),
            engine: PerOs::default(),
            safety: SafetyPart::default(),
            keyboards: Vec::new(),
            devices: Vec::new(),
            bindings: Vec::new(),
            groups: Vec::new(),
            apps: Vec::new(),
            actions: Vec::new(),
            sessions: Vec::new(),
            rows_enable: Vec::new(),
            rows_disable: Vec::new(),
            reserved: Vec::new(),
            unassigned_vks: None,
            overlay: None,
            config_root: None,
        }
    }
}
