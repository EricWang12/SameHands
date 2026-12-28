//! The shortcut list of the settings app: every row in plain words, the file edits behind each
//! change, and what a change would clash with. Pure; works on the text of `samehands.toml`.

use crate::ScancodeMap;
use crate::compile::{AdvisoryFacts, CompileOutput, HostFacts, compile, is_essential};
use crate::diag::{Diag, Severity};
use crate::edit::{Layout, NewValue, Op, RIGHT_KEYS, Sides, as_printed};
use crate::impls::{Host, Impls};
use crate::labels::{caps, esc_alone, os_chord, passes_as, user_chord};
use crate::model::{ActionPart, BindEntry, BindValue, FileModel, ImplDef, ImplForm, Scope, SeqStep};
use crate::parse::Parser;
use crate::terminals::{self, Described, Terminal};
use crate::{FileKind, SourceFile, builtin};
use samehands_core::binding::Binding;
use samehands_core::config::{BelowHookFacts, KeyboardProfile};
use samehands_core::keymap::ContextMode;
use samehands_core::{Convention, Key, Os, OutChord, Role, Trigger, TriggerKey};
use std::collections::HashMap;

/// What a shortcut does.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum What {
    /// An action of the catalog, by id.
    Action(String),
    /// Presses a shortcut of the computer's own.
    Send(OutChord),
    /// Nothing happens.
    Nothing,
    /// The app gets the keys as if Same Hands had no rule.
    PassThrough,
    /// Something this app shows but does not edit (typed text, a macro).
    Other(&'static str),
}

impl What {
    fn value(&self, scope: &Scope) -> Option<NewValue> {
        Some(match self {
            What::Action(id) => NewValue::Action(id.clone()),
            What::Send(c) => NewValue::Send(*c),
            What::Nothing => NewValue::Block,
            // Everywhere is no word about terminals, which keep unlisted ⌘ keys from their program.
            What::PassThrough if *scope == Scope::Global => NewValue::Unbind,
            What::PassThrough => NewValue::Passthrough,
            What::Other(_) => return None,
        })
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RowOrigin {
    /// As Same Hands ships it.
    Default,
    /// A shipped shortcut the user moved (`was`), or keys that now do something else.
    Changed { was: Option<Trigger>, instead_of: Option<String> },
    /// Added by the user.
    Yours,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowState {
    On,
    Off,
    /// Ships switched off.
    OffByDefault,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub scope: Scope,
    /// "Everywhere", "Browsers", "Google Chrome".
    pub place: String,
    pub trigger: Trigger,
    pub what: What,
    pub title: String,
    pub group: &'static str,
    /// What the computer gets.
    pub result: String,
    pub origin: RowOrigin,
    pub state: RowState,
    /// Keeps an app safe (Control+C in terminals); not editable here.
    pub protected: bool,
    pub note: Option<String>,
    /// How the user's file spells the row behind this one, if it is the user's.
    written: Option<Trigger>,
    /// A shipped row for some apps that a wider rule of the user's beats.
    overruled: bool,
    /// Its action cannot work in this place (terminals have no "Save").
    dead: bool,
    /// A shipped row that would be off even without the user's row on its keys (`[rows] disable`).
    asleep: bool,
    host: Os,
}

/// An action the user can pick for a shortcut.
#[derive(Clone, Debug)]
pub struct ActionInfo {
    pub id: String,
    pub title: String,
    pub group: &'static str,
    pub result: String,
    /// Works only in this app.
    pub app: Option<String>,
}

/// Where a rule can apply.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Place {
    pub scope: Scope,
    pub name: String,
    /// The kinds of app an app belongs to; their rules apply to it as well.
    pub groups: Vec<Scope>,
    /// The program files of an app, lower case.
    pub exes: Vec<String>,
}

pub struct Library {
    /// The computer all of this is about.
    pub host: Os,
    /// In reading order: by group, then as shipped.
    pub rows: Vec<Row>,
    pub actions: Vec<ActionInfo>,
    pub places: Vec<Place>,
    /// By name; also those that are switched off.
    pub terminals: Vec<Terminal>,
    /// The keys that act as the Windows key.
    pub windows_keys: Vec<Key>,
    /// `None`: the user's file has a mix of its own.
    pub sides: Option<Sides>,
    /// `None`: the user's file has a mix of its own.
    pub layout: Option<Layout>,
    /// The keys that do ⌘ while they are not the Windows key.
    commands: Vec<Key>,
    /// The user's file as the engine sees it.
    pub problems: Vec<Diag>,
    /// Whose shortcuts the user is used to. With the computer's own, none of the rows is in force.
    pub habits: Convention,
    /// Why the engine ignores the whole file, if it does.
    pub rejected: Option<String>,
    /// Program files of apps Same Hands never translates in (remote desktops, virtual PCs), lower case.
    pub left_alone: Vec<String>,
    /// The same apps by their ids.
    pub(crate) alone: Vec<String>,
    /// The ids of the keyboards Same Hands leaves alone.
    pub left_out: Vec<String>,
    /// Which key plays which part, once the keyboard map is active.
    pub keyboard: KeyboardProfile,
    /// The keyboard map these settings need.
    pub map: ScancodeMap,
    below: BelowHookFacts,
    /// Every app the files describe for this computer, also what is switched off.
    pub(crate) apps: Vec<Described>,
    /// The ids of all apps and groups, for whatever system.
    pub(crate) ids: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Change {
    /// The state the editor was left in.
    Save {
        to: Trigger,
        place: Scope,
        what: What,
    },
    TurnOff,
    TurnOn,
    /// Back to how Same Hands ships it.
    Reset,
    /// Only for rows the user added.
    Delete,
}

/// What stands in the way of an edit.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Clash {
    /// It cannot work; saving is not offered.
    Refuse(String),
    /// It works, and this is what else changes.
    Warn(String),
}

impl Clash {
    pub fn text(&self) -> &str {
        match self {
            Clash::Refuse(s) | Clash::Warn(s) => s,
        }
    }
}

pub const GROUPS: [(&str, &[&str]); 9] = [
    ("Screenshots", &["screenshot"]),
    ("Copy, paste and edit", &["edit", "clipboard"]),
    ("Move and select text", &["text"]),
    ("Files and documents", &["doc", "file"]),
    ("Tabs and browsing", &["tab", "nav", "browser"]),
    ("Apps and windows", &["app", "window", "desktop"]),
    ("Format and zoom", &["format", "view"]),
    ("System, sound and language", &["system", "launcher", "input", "media", "keypad", "samehands"]),
    ("VS Code", &["vscode"]),
];
/// Rows that press a shortcut of the computer's own, type text, or switch keys off.
const CUSTOM: &str = "Your own";
/// Shipped rows that keep a shortcut of the computer from firing, or keep Same Hands out of the way.
const QUIET: &str = "Switched off or left alone";

/// A file as the engine would see it after the Restart, and the facts for `explain`.
fn compile_live(text: &str, os: Os) -> CompileOutput {
    let files = crate::with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, text)]);
    let (none, mut facts) = (AdvisoryFacts::default(), HostFacts::on(os));
    if os == Os::Windows {
        facts.active_map = Some(compile(&files, &facts, &none, 1, false).keyboard.desired_map);
    }
    compile(&files, &facts, &none, 1, false)
}

struct Catalog<'a> {
    out: &'a CompileOutput,
    actions: Vec<(ActionPart, Impls)>,
    aliases: HashMap<String, String>,
    index: HashMap<String, usize>,
}

impl Catalog<'_> {
    fn new<'a>(models: &[FileModel], out: &'a CompileOutput) -> Catalog<'a> {
        let mut c = Catalog { out, actions: Vec::new(), aliases: HashMap::new(), index: HashMap::new() };
        for a in models.iter().flat_map(|m| &m.actions) {
            let i = *c.index.entry(a.id.clone()).or_insert_with(|| {
                c.actions.push((a.clone(), Impls::default()));
                c.actions.len() - 1
            });
            let (old, impls) = &mut c.actions[i];
            impls.add(a);
            if a.title.is_some() {
                old.title = a.title.clone();
            }
            old.applies_gui = a.applies_gui.or(old.applies_gui);
        }
        for (a, _) in &c.actions {
            c.aliases.extend(a.aliases.iter().map(|al| (al.clone(), a.id.clone())));
        }
        c
    }

    fn host(&self) -> Os {
        self.out.config.host
    }

    fn find(&self, id: &str) -> Option<&(ActionPart, Impls)> {
        let id = self.aliases.get(id).map(String::as_str).unwrap_or(id);
        self.index.get(id).map(|i| &self.actions[*i])
    }

    fn get(&self, id: &str) -> Option<&ActionPart> {
        self.find(id).map(|(a, _)| a)
    }

    /// How `impls` says to do it in `chain` (an app and its groups; empty = anywhere), and how elsewhere.
    fn ways(&self, impls: &Impls, chain: &[Scope]) -> [Option<ImplDef>; 2] {
        let sessions = &self.out.config.keymap.sessions;
        let host = Host { os: self.host(), has_session: &|name| sessions.iter().any(|s| s.name == name) };
        [impls.in_place(chain, &host), impls.everywhere(&host)].map(|found| found.map(|(i, _)| i))
    }

    fn title(&self, id: &str) -> String {
        self.get(id).and_then(|a| a.title.clone()).unwrap_or_else(|| id.to_string())
    }

    /// Whether `id` needs a normal window, with nothing of its own for the terminals in `chain`.
    fn gui_only(&self, id: &str, chain: &[Scope]) -> bool {
        self.find(id)
            .is_some_and(|(a, impls)| a.applies_gui == Some(true) && self.ways(impls, chain)[0].is_none())
    }

    /// What the computer gets when `id` runs in `chain`.
    fn result(&self, id: &str, chain: &[Scope], depth: u8) -> String {
        let Some((_, impls)) = self.find(id) else { return "Unknown action".into() };
        let Some(imp) = self.ways(impls, chain).into_iter().flatten().next() else { return "Nothing".into() };
        match &imp.form {
            ImplForm::Chord(c) => os_chord(c),
            ImplForm::Seq(steps) => {
                let s: Vec<String> = steps
                    .iter()
                    .filter_map(|s| match s {
                        SeqStep::Chord(c) => Some(os_chord(c)),
                        SeqStep::Action(id) if depth < 4 => Some(self.result(id, chain, depth + 1)),
                        SeqStep::Text(_) => Some("text".into()),
                        _ => None,
                    })
                    .collect();
                s.join(", then ")
            }
            ImplForm::Session(name) => {
                let session = self.out.config.keymap.sessions.iter().find(|s| s.name == *name);
                session.map_or_else(
                    || name.replace('_', " "),
                    |s| {
                        let mods = s.hold.union(s.start.mods);
                        format!("{}, held", os_chord(&OutChord { os: self.host(), mods, key: s.start.key }))
                    },
                )
            }
            ImplForm::Builtin { name, command, op, reverse } => {
                match (name.as_str(), command.as_deref().or(op.as_deref())) {
                    ("lock", _) if self.host() == Os::Windows => "Locks the PC",
                    ("lock", _) => "Locks the screen",
                    ("syscommand", Some("minimize")) => "Minimizes the window",
                    ("syscommand", Some("maximize_toggle")) => "Maximizes or restores the window",
                    ("syscommand", Some("fullscreen_toggle")) => "Fills the screen, or goes back",
                    ("syscommand", _) => "Closes the window",
                    ("ensure_num_lock", _) => "Keeps the keypad on numbers",
                    ("task_manager", _) => "Opens the system monitor",
                    ("quit_app", _) if self.host() == Os::Linux => "Quits the app",
                    ("quit_app" | "close_app_windows", _) => "Closes all of the app's windows",
                    ("hide_app" | "minimize_app_windows", _) => "Minimizes all of the app's windows",
                    ("hide_others", _) => "Minimizes the other apps",
                    ("cycle_app_windows", _) if *reverse => "Brings the app's previous window forward",
                    ("cycle_app_windows", _) => "Brings the app's next window forward",
                    ("samehands", Some("pause_toggle")) => "Pauses or resumes Same Hands",
                    ("samehands", Some("reload")) => "Reads your settings again",
                    ("samehands", Some("reset_keyboard")) => "Releases every key",
                    ("samehands", _) => "Shows Same Hands' status",
                    _ => "Handled by Same Hands",
                }
                .into()
            }
            ImplForm::Unsupported(to) if depth < 4 && self.get(to).is_some() => {
                self.result(to, chain, depth + 1)
            }
            ImplForm::Unsupported(to) if to == "passthrough" => "Left to the app".into(),
            _ => "Nothing".into(),
        }
    }
}

fn group_of(category: Option<&str>) -> &'static str {
    GROUPS.iter().find(|(_, c)| category.is_some_and(|x| c.contains(&x))).map_or(CUSTOM, |(g, _)| g)
}

/// A binding as it counts on this computer: what is said `on` it applied, other systems' rows left out.
struct Entry<'a> {
    e: &'a BindEntry,
    trigger: Trigger,
    what: What,
    /// `passthrough`: the app gets the keys even where chords without a rule do nothing.
    native: bool,
    state: RowState,
}

fn what(v: &BindValue, cat: &Catalog<'_>) -> What {
    match v {
        BindValue::Action { id } => What::Action(cat.get(id).map_or_else(|| id.clone(), |a| a.id.clone())),
        BindValue::Send(c) => What::Send(*c),
        BindValue::Block => What::Nothing,
        BindValue::Unbind | BindValue::Passthrough => What::PassThrough,
        BindValue::Text(_) => What::Other("Types text"),
        BindValue::Seq(_) => What::Other("Runs a macro"),
        BindValue::Inert(_) => What::Other("Not available here"),
    }
}

struct Builder<'a> {
    cat: &'a Catalog<'a>,
    places: &'a [Place],
    out: &'a CompileOutput,
}

impl Builder<'_> {
    fn chain(&self, scope: &Scope) -> Vec<Scope> {
        let groups =
            self.places.iter().find(|p| p.scope == *scope).map(|p| p.groups.clone()).unwrap_or_default();
        std::iter::once(scope.clone()).chain(groups).filter(|s| *s != Scope::Global).collect()
    }

    fn title(&self, w: &What) -> String {
        match w {
            What::Action(id) => self.cat.title(id).trim_start_matches("VS Code: ").to_string(),
            What::Send(c) => format!("Press {}", os_chord(c)),
            What::Nothing => "Switched off keys".into(),
            What::PassThrough => "Left to the app".into(),
            What::Other(s) => s.to_string(),
        }
    }

    /// Whether the engine has nothing to send for `w` in `scope`.
    fn dead(&self, w: &What, scope: &Scope) -> bool {
        let What::Action(id) = w else { return false };
        self.context(scope).is_some_and(|c| self.out.contexts[c].terminal)
            && self.cat.gui_only(id, &self.chain(scope))
    }

    fn context(&self, scope: &Scope) -> Option<usize> {
        let name = scope.describe();
        self.out.contexts.iter().position(|c| match scope {
            Scope::Global => true,
            Scope::App(a) => c.name == *a,
            Scope::Group(_) => c.chain.contains(&name),
        })
    }

    fn result(&self, w: &What, scope: &Scope, trigger: &Trigger) -> String {
        match w {
            // As if there were no rule.
            w if self.dead(w, scope) && esc_alone(trigger) => "Esc".into(),
            w if self.dead(w, scope) => self.passes(scope, trigger),
            What::Action(id) => self.cat.result(id, &self.chain(scope), 0),
            What::Send(c) => os_chord(c),
            What::Nothing => "Nothing".into(),
            What::PassThrough => self.passes(scope, trigger),
            What::Other(s) => s.to_string(),
        }
    }

    /// What the computer gets for a binding of the files.
    fn gets(&self, x: &Entry<'_>) -> String {
        match passes_as(&x.trigger, self.cat.host()) {
            Some(c) if x.native => os_chord(&c),
            _ => self.result(&x.what, &x.e.scope, &x.trigger),
        }
    }

    /// What the app gets when no rule claims the chord there.
    fn passes(&self, scope: &Scope, trigger: &Trigger) -> String {
        let km = &self.out.config.keymap;
        let fallback = km.context(self.context(scope).unwrap_or(0) as u16).fallback[trigger.roles.index()];
        let blocked =
            matches!(km.binding(fallback), Binding::Swallow | Binding::Unsupported { pass: false, .. });
        match passes_as(trigger, self.cat.host()) {
            Some(c) if !blocked => os_chord(&c),
            _ => "Nothing".into(),
        }
    }

    fn row(&self, x: &Entry<'_>) -> Row {
        let category = match &x.what {
            What::Action(id) => self.cat.get(id).and_then(|a| a.category.as_deref()),
            _ => None,
        };
        let place = self.places.iter().find(|p| p.scope == x.e.scope).map(|p| p.name.clone());
        Row {
            scope: x.e.scope.clone(),
            place: place.unwrap_or_else(|| x.e.scope.describe()),
            trigger: x.trigger,
            what: x.what.clone(),
            title: self.title(&x.what),
            group: if x.e.builtin && category.is_none() { QUIET } else { group_of(category) },
            result: self.gets(x),
            origin: if x.e.builtin { RowOrigin::Default } else { RowOrigin::Yours },
            state: x.state,
            protected: x.e.builtin && x.e.protect,
            note: None,
            written: (!x.e.builtin).then_some(x.e.trigger),
            overruled: false,
            dead: self.dead(&x.what, &x.e.scope),
            asleep: x.e.builtin && x.state != RowState::On,
            host: self.cat.host(),
        }
    }

    /// Any rule of the user's beats every shipped one, also a shipped one for a single app: only
    /// protected rows and the user's own rows for that place stand.
    fn overrule(&self, r: &mut Row, entries: &[Entry<'_>]) {
        if r.written.is_some() || r.protected || r.scope == Scope::Global {
            return;
        }
        let groups = self.places.iter().find(|p| p.scope == r.scope).map_or(&[][..], |p| &p.groups);
        let wider = groups.iter().chain([&Scope::Global]).find_map(|s| {
            entries.iter().rfind(|x| {
                !x.e.builtin && x.e.scope == *s && x.trigger == r.trigger && x.state == RowState::On
            })
        });
        let Some(u) = wider.filter(|u| u.what != r.what) else { return };
        let place = match self.places.iter().find(|p| p.scope == u.e.scope) {
            Some(p) if p.scope != Scope::Global => format!("in {}", p.name),
            _ => "everywhere".into(),
        };
        let keys = user_chord(&r.trigger);
        r.note = Some(match &u.what {
            What::Nothing => format!("{keys} does nothing {place}"),
            What::PassThrough => format!("{keys} is left to the app {place}"),
            w => format!("{keys} is “{}” {place}", self.title(w)),
        });
        r.overruled = true;
        if r.state == RowState::On {
            r.state = RowState::Off;
        }
    }
}

/// Everything the app shows on `os`, for the text of the user's `samehands.toml`. A file that does not
/// parse gives the shipped shortcuts and says why in `problems`.
pub fn library(text: &str, os: Os) -> Library {
    let mut models: Vec<FileModel> = Vec::new();
    let (mut diags, mut ordinal) = (Vec::new(), 0);
    let mut files = builtin::sources();
    files.push(SourceFile::new("samehands.toml", FileKind::User, text));
    for (i, f) in files.iter().enumerate() {
        models.push(Parser::new(i, f, &mut diags, &mut ordinal).parse(&f.text));
    }
    let ignored = models.pop_if(|m| m.rejected).is_some();
    let out = compile_live(text, os);
    let problems: Vec<Diag> = out
        .diagnostics
        .iter()
        .filter(|d| d.file == "samehands.toml" && d.severity > Severity::Info)
        .cloned()
        .collect();
    let cat = Catalog::new(&models, &out);
    let (places, left_alone, alone) = places(&models, os);
    let b = Builder { cat: &cat, places: &places, out: &out };

    let entries = entries(&models, &cat, os);
    let mut rows = Vec::new();
    for p in &places {
        let (shipped, user): (Vec<&Entry>, Vec<&Entry>) =
            entries.iter().filter(|x| x.e.scope == p.scope).partition(|x| x.e.builtin);
        rows.extend(merge(&b, &shipped, &user, &entries));
    }
    rows.iter_mut().for_each(|r| b.overrule(r, &entries));
    let order =
        |g: &str| GROUPS.iter().position(|(n, _)| *n == g).unwrap_or(GROUPS.len() + usize::from(g == QUIET));
    rows.sort_by_key(|r| order(r.group));

    let mut actions: Vec<ActionInfo> = cat
        .actions
        .iter()
        .map(|(a, _)| ActionInfo {
            id: a.id.clone(),
            title: cat.title(&a.id).trim_start_matches("VS Code: ").to_string(),
            group: group_of(a.category.as_deref()),
            result: cat.result(&a.id, &[], 0),
            app: a.app.clone(),
        })
        .filter(|a| a.result != "Nothing")
        .collect();
    actions.sort_by_key(|a| order(a.group));

    let rejected = ignored.then(|| {
        let why = problems.iter().find(|p| p.is_error());
        why.map_or_else(|| "it cannot be used".to_string(), |p| plain(p.message.trim_end_matches('.')))
    });
    // Of the keyboard in use; the user's file comes last.
    let used = || models.iter().flat_map(|m| &m.keyboards).filter(|k| k.id == out.config.keyboard.id);
    let windows_keys = used().rev().find_map(|k| k.windows_key.clone());
    let windows_keys = windows_keys.map_or_else(|| vec![Key::MetaRight], |(k, _)| k);
    // Its last word on the part of a key; `Some(None)`: it plays none.
    let part = |habits, key: Key| used().flat_map(|k| k.roles(habits)).rfind(|r| r.0 == key).map(|r| r.1);
    let plain = |key: Key| part(Convention::Mac, key) == Some(None);
    let sides = if RIGHT_KEYS.iter().all(|k| plain(*k) || (*k == Key::MetaRight && windows_keys.contains(k)))
    {
        Some(Sides::LeftOnly)
    } else if !RIGHT_KEYS.iter().any(|k| plain(*k)) {
        Some(Sides::Both)
    } else {
        None
    };
    let shipped = |key: Key| used().next()?.roles(out.habits).iter().rfind(|r| r.0 == key).map(|r| r.1);
    let keys = as_printed(out.habits);
    let layout = if keys.iter().all(|(k, ..)| part(out.habits, *k) == shipped(*k)) {
        Some(Layout::Copied)
    } else if keys.iter().all(|(k, _, role)| match part(out.habits, *k).flatten() {
        Some(r) => r.role() == *role,
        // Without a part in Windows shortcuts a key is what it says.
        None => out.habits == Convention::Win,
    }) {
        Some(Layout::AsPrinted)
    } else {
        None
    };
    let is_command = |k: &Key| part(Convention::Mac, *k).flatten().is_some_and(|r| r.role() == Role::Cmd);
    let apps = terminals::described(&models, os);
    let ids = |m: &FileModel| {
        m.apps.iter().map(|a| a.id.clone()).chain(m.groups.iter().map(|g| g.id.clone())).collect::<Vec<_>>()
    };
    Library {
        host: os,
        rows,
        actions,
        places,
        terminals: terminals::list(&models, &apps, &out),
        apps,
        ids: models.iter().flat_map(ids).collect(),
        windows_keys,
        sides,
        layout,
        commands: Key::all().filter(is_command).collect(),
        problems,
        rejected,
        left_alone,
        alone,
        habits: out.habits,
        left_out: out.left_out.clone(),
        keyboard: out.config.keyboard.clone(),
        map: out.keyboard.desired_map.clone(),
        below: out.config.below_hook.clone(),
    }
}

/// Everywhere, then kinds of app, then apps; only what there is for this system (or the user has made), is
/// switched on and is translated. Also the program files and the ids of the apps that are not translated.
fn places(models: &[FileModel], os: Os) -> (Vec<Place>, Vec<String>, Vec<String>) {
    let mut out =
        vec![Place { scope: Scope::Global, name: "Everywhere".into(), groups: Vec::new(), exes: Vec::new() }];
    let mut groups: Vec<(String, String, bool, i64)> = Vec::new();
    for g in models.iter().flat_map(|m| &m.groups) {
        let raw = matches!(g.mode, Some(m) if m != ContextMode::Active);
        match groups.iter_mut().find(|x| x.0 == g.id) {
            Some(x) => {
                x.1 = g.title.clone().unwrap_or_else(|| x.1.clone());
                x.2 |= raw;
            }
            None => groups.push((
                g.id.clone(),
                g.title.clone().unwrap_or_else(|| g.id.clone()),
                raw,
                g.priority.unwrap_or(0),
            )),
        }
    }
    groups.sort_by_key(|g| -g.3);
    let mut apps: Vec<(String, String, Vec<String>, bool)> = Vec::new();
    for a in models.iter().flat_map(|m| m.apps_on(os)) {
        let here = a.matchers.get(os).is_some_and(|m| !m.is_empty());
        match apps.iter_mut().find(|x| x.0 == a.id) {
            Some(x) => {
                x.1 = a.name.clone().unwrap_or_else(|| x.1.clone());
                x.2.extend(a.groups.iter().cloned());
                x.3 |= here;
            }
            None => apps.push((
                a.id.clone(),
                a.name.clone().unwrap_or_else(|| a.id.clone()),
                a.groups.clone(),
                here,
            )),
        }
    }
    let off = |id: &str| {
        let mut said =
            models.iter().flat_map(|m| m.apps_on(os)).filter(|a| a.id == id).filter_map(|a| a.enabled);
        said.next_back() == Some(false)
    };
    let untouched = |id: &String| groups.iter().any(|g| g.0 == *id && g.2);
    let user = models.iter().rfind(|m| m.kind == FileKind::User);
    let empty = |id: &String| {
        !apps.iter().any(|a| a.3 && a.2.contains(id))
            && !user.is_some_and(|m| m.groups.iter().any(|g| g.id == *id))
    };
    out.extend(groups.iter().filter(|g| !g.2 && !empty(&g.0)).map(|g| Place {
        scope: Scope::Group(g.0.clone()),
        name: g.1.clone(),
        groups: Vec::new(),
        exes: Vec::new(),
    }));
    let exes = |id: &str| -> Vec<String> {
        let parts = models.iter().flat_map(|m| m.apps_on(os)).filter(|a| a.id == id);
        // A part of an app (its terminal) is not the app.
        let whole = parts.filter_map(|a| a.matchers.get(os)).flatten().filter(|m| m.focus_class.is_empty());
        whole.flat_map(|m| m.exe.clone()).collect()
    };
    let (left_alone, apps): (Vec<_>, Vec<_>) =
        apps.into_iter().filter(|a| a.3 && !off(&a.0)).partition(|a| a.2.iter().any(untouched));
    let mut apps: Vec<Place> = apps
        .iter()
        .map(|a| Place {
            scope: Scope::App(a.0.clone()),
            name: a.1.clone(),
            groups: groups.iter().filter(|g| a.2.contains(&g.0)).map(|g| Scope::Group(g.0.clone())).collect(),
            exes: exes(&a.0),
        })
        .collect();
    apps.sort_by_key(|a| a.name.to_lowercase());
    out.extend(apps);
    let files = left_alone.iter().flat_map(|a| exes(&a.0)).collect();
    (out, files, left_alone.into_iter().map(|a| a.0).collect())
}

fn entries<'a>(models: &'a [FileModel], cat: &Catalog<'_>, os: Os) -> Vec<Entry<'a>> {
    let user = models.iter().rfind(|m| m.kind == FileKind::User);
    let listed = |rows: Option<&Vec<(String, crate::model::Origin)>>, id: &Option<String>| {
        rows.is_some_and(|r| r.iter().any(|(x, _)| Some(x) == id.as_ref()))
    };
    let tags = models.iter().rev().find_map(|m| m.profile.disable_tags.as_ref());
    // Only the shortcuts of the other system need Same Hands.
    let foreign = os.shortcuts().other();
    let mut out = Vec::new();
    for b in models.iter().flat_map(|m| &m.bindings).filter(|b| b.trigger.convention == foreign) {
        if b.disabled || b.only.as_ref().is_some_and(|o| !o.contains(&os)) {
            continue;
        }
        let (mut trigger, mut value) = (b.trigger, &b.value);
        if let Some(on) = b.on.get(os) {
            if on.disabled {
                continue;
            }
            trigger = on.trigger.unwrap_or(trigger);
            value = on.value.as_ref().unwrap_or(value);
        }
        let Some(value) = value.on(os).filter(|v| !matches!(v, BindValue::Inert(_))) else { continue };
        let state = if listed(user.map(|m| &m.rows_disable), &b.id)
            || tags.is_some_and(|t| b.tags.iter().any(|x| t.contains(x)))
        {
            RowState::Off
        } else if b.enabled || listed(user.map(|m| &m.rows_enable), &b.id) {
            RowState::On
        } else if b.builtin {
            RowState::OffByDefault
        } else {
            RowState::Off
        };
        let native = matches!(value, BindValue::Passthrough);
        out.push(Entry { e: b, trigger, what: what(&value, cat), native, state });
    }
    out
}

/// One place: shipped rows with the user's rows laid over them.
fn merge(b: &Builder, shipped: &[&Entry], user: &[&Entry], all: &[Entry]) -> Vec<Row> {
    // The last user row for a chord is the one in force.
    let over = |t: &Trigger| user.iter().rposition(|u| u.trigger == *t && u.state == RowState::On);
    let off = |u: &Entry| matches!(u.what, What::Nothing | What::PassThrough);
    // Shipped rows whose keys now do something else, and the user row that took each action over.
    let mut moved_to: HashMap<usize, usize> = HashMap::new();
    for (i, s) in shipped.iter().enumerate() {
        if !over(&s.trigger).is_some_and(|u| user[u].what != s.what) {
            continue;
        }
        let new_home = user.iter().enumerate().position(|(j, u)| {
            u.what == s.what
                && !moved_to.values().any(|x| *x == j)
                && !shipped.iter().any(|o| o.trigger == u.trigger && o.what == u.what)
        });
        if let Some(j) = new_home {
            moved_to.insert(i, j);
        }
    }
    let mut out = Vec::new();
    let mut shown = vec![false; user.len()];
    for (i, s) in shipped.iter().enumerate() {
        let mut r = b.row(s);
        let Some(j) = over(&s.trigger) else {
            out.push(r);
            continue;
        };
        let u = user[j];
        if let Some(&home) = moved_to.get(&i) {
            shown[home] = true;
            let mut m = b.row(user[home]);
            m.origin = RowOrigin::Changed { was: Some(s.trigger), instead_of: None };
            out.push(m);
            shown[j] |= off(u);
        } else if u.what == s.what {
            shown[j] = true;
            let mut wider = b.row(s);
            b.overrule(&mut wider, all);
            let changed = s.state != RowState::On || wider.overruled;
            r = b.row(u);
            r.protected = s.e.protect;
            r.origin =
                if changed { RowOrigin::Changed { was: None, instead_of: None } } else { RowOrigin::Default };
            out.push(r);
        } else if off(u) {
            shown[j] = true;
            r.state = RowState::Off;
            r.origin = RowOrigin::Changed { was: None, instead_of: None };
            r.written = Some(u.e.trigger);
            if u.what == What::PassThrough {
                r.note = Some(format!("Apps get {}", b.gets(u)));
            }
            out.push(r);
        } else {
            // Its keys do something else now. It stays listed, so that it can get new ones.
            if !moved_to.values().any(|x| *x == j) {
                shown[j] = true;
                let mut m = b.row(u);
                m.origin = RowOrigin::Changed { was: None, instead_of: Some(b.title(&s.what)) };
                out.push(m);
            }
            r.state = RowState::Off;
            r.origin = RowOrigin::Changed { was: None, instead_of: None };
            r.note = Some(format!("{} is now “{}”", user_chord(&s.trigger), b.title(&u.what)));
            out.push(r);
        }
    }
    out.extend(user.iter().zip(shown).filter(|(_, s)| !s).map(|(u, _)| b.row(u)));
    out
}

impl Row {
    /// The row lost its keys to another shortcut.
    pub fn displaced(&self) -> bool {
        self.state == RowState::Off && self.written.is_none() && self.origin != RowOrigin::Default
    }

    pub fn editable(&self) -> bool {
        !self.protected
    }

    /// Every word of `query` appears somewhere in the row, or the query is one of its chords.
    pub fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_lowercase();
        let chord = ["command", "option", "control"]
            .iter()
            .zip(["cmd", "opt", "ctrl"])
            .fold(q.clone(), |s, (long, short)| s.replace(long, short));
        let joined = chord.split_whitespace().collect::<Vec<_>>().join("+");
        if chord.chars().any(|c| "⌘⌥⌃⇧+".contains(c)) || joined != chord {
            let t = Trigger::parse(&joined, self.trigger.convention).ok().map(|(t, _)| t);
            // With one of these it can be what the computer gets: nobody presses ⌘ for a Windows shortcut.
            let sent = |t: &Trigger| {
                t.roles.contains(Role::Win) || t.convention == Convention::Win && t.roles.contains(Role::Cmd)
            };
            if t.is_some_and(|t| !t.roles.is_empty() && !sent(&t)) {
                return t == Some(self.trigger);
            }
            if let Ok((c, _)) = OutChord::parse(&joined, self.host) {
                return self.result == os_chord(&c) || t == Some(self.trigger);
            }
            // The Windows key, on a computer that has no shortcuts with it.
            if t.is_some_and(|t| !t.roles.is_empty()) {
                return t == Some(self.trigger);
            }
        }
        let instead = match &self.origin {
            RowOrigin::Changed { instead_of: Some(s), .. } => s.as_str(),
            _ => "",
        };
        let hay = format!(
            "{} {instead} {} {} {} {} {}",
            self.title,
            self.group,
            self.place,
            self.result,
            user_chord(&self.trigger),
            self.trigger.canonical().replace('+', " ")
        )
        .to_lowercase();
        q.split_whitespace().all(|w| hay.contains(w))
    }
}

impl Library {
    /// The part a physical key plays once the keyboard map is active. The map can make two keys one:
    /// with left ⌘ sent as Right Ctrl, a right ⌃ (on Apple keyboards with a number pad) is a ⌘ too.
    pub fn role_of(&self, key: Key) -> Option<Role> {
        self.keyboard.role_of(self.below.physical(self.below.os_key(key))).map(|r| r.role())
    }

    /// The key that is ⌘ once the keyboard map is active: the left one, if there is one.
    pub fn command(&self) -> Option<Key> {
        let left = [Key::MetaLeft, Key::AltLeft].into_iter();
        left.chain(Key::all()).find(|k| self.keyboard.role_of(*k).is_some_and(|r| r.role() == Role::Cmd))
    }

    /// The last ⌘ key cannot: without one, no Mac shortcut works.
    pub fn can_be_windows_key(&self, key: Key) -> bool {
        self.commands != [key]
    }

    pub fn place(&self, scope: &Scope) -> String {
        self.places.iter().find(|p| p.scope == *scope).map_or_else(|| scope.describe(), |p| p.name.clone())
    }

    /// The rows whose rules apply in `scope`: its own and those of its kinds of app.
    pub fn rows_in<'a>(&'a self, scope: &'a Scope) -> impl Iterator<Item = &'a Row> {
        let groups =
            self.places.iter().find(|p| p.scope == *scope).map(|p| p.groups.as_slice()).unwrap_or(&[]);
        self.rows.iter().filter(move |r| r.scope == *scope || groups.contains(&r.scope))
    }

    /// Whether a rule for `wide` also counts in `narrow`.
    fn covers(&self, wide: &Scope, narrow: &Scope) -> bool {
        *wide == Scope::Global
            || wide == narrow
            || self.places.iter().any(|p| p.scope == *narrow && p.groups.contains(wide))
    }

    pub fn plan_add(&self, scope: &Scope, trigger: Trigger, what: &What) -> Vec<Op> {
        let value = what.value(scope);
        value.map(|value| Op::Set { scope: scope.clone(), trigger, value }).into_iter().collect()
    }

    /// The user's row in force at a chord.
    fn user_at(&self, scope: &Scope, t: &Trigger) -> Option<&Row> {
        self.rows.iter().find(|r| r.scope == *scope && r.trigger == *t && r.written.is_some())
    }

    /// The user's rows to delete so that the shipped shortcut at `t` works again, together with
    /// those that lost or found their keys because of it.
    fn way_home(&self, scope: &Scope, t: Trigger) -> Vec<Op> {
        let (mut todo, mut seen, mut ops) = (vec![t], Vec::new(), Vec::new());
        while let Some(t) = todo.pop() {
            if seen.contains(&t) {
                continue;
            }
            seen.push(t);
            if let Some(r) = self.user_at(scope, &t)
                && let RowOrigin::Changed { was: Some(home), .. } = r.origin
            {
                todo.push(home);
            }
            ops.push(Op::Remove { scope: scope.clone(), trigger: t });
        }
        ops
    }
}

/// The file edits behind `change`. Empty when there is nothing to do.
pub fn plan(lib: &Library, row: &Row, change: &Change) -> Vec<Op> {
    let (s, t) = (&row.scope, row.trigger);
    let set = |scope: &Scope, trigger: Trigger, w: &What| -> Vec<Op> { lib.plan_add(scope, trigger, w) };
    let shipped = shipped_at(s, &t, lib.host);
    // The keys of a shortcut that goes away do nothing, so that ⌘T does not still open a tab as Ctrl+T.
    // Where doing nothing was the point, the computer gets them back.
    let gone = if row.what == What::Nothing { What::PassThrough } else { What::Nothing };
    // A row of the user's moves with everything written on it.
    let relocate = |from: Trigger, into: &Scope, to: Trigger, w: &What| {
        let mut ops = vec![Op::Move { scope: s.clone(), from, into: into.clone(), to }];
        if *w != row.what {
            ops.extend(set(into, to, w));
        } else if row.state != RowState::On {
            ops.push(Op::Enable { scope: into.clone(), trigger: to, on: true });
        }
        ops
    };
    match change {
        // Its own keys belong to the wider rule: a row for this place takes them back.
        Change::TurnOn if row.overruled => set(s, t, &row.what),
        Change::Save { to, place, what } if row.overruled => set(place, *to, what),
        Change::Save { to, place, what } if place != s => match row.written {
            Some(from) if row.origin == RowOrigin::Yours => relocate(from, place, *to, what),
            _ => {
                let mut ops = set(place, *to, what);
                if *to != t {
                    ops.extend(set(place, t, &gone));
                } else if *what == row.what && !lib.covers(place, s) {
                    // The same shortcut for fewer apps: it stops in the others.
                    ops.extend(set(s, t, &gone));
                }
                ops
            }
        },
        Change::Save { to, what, .. } if *to == t => match shipped {
            _ if *what == row.what && row.state == RowState::On => Vec::new(),
            Some((w, true)) if w == *what => vec![Op::Remove { scope: s.clone(), trigger: t }],
            _ => set(s, t, what),
        },
        Change::Save { to, what, .. } => match (row.written, &row.origin) {
            (Some(from), RowOrigin::Changed { was: Some(home), .. }) if to == home && *what == row.what => {
                [from, *home].map(|trigger| Op::Remove { scope: s.clone(), trigger }).into()
            }
            (Some(from), _) if shipped.as_ref().is_none_or(|(w, _)| *w != row.what) => {
                relocate(from, s, *to, what)
            }
            // A shipped row stays in the catalog: the new keys get its action, the old ones nothing
            // (unless they already belong to another shortcut).
            _ => {
                let mut ops = set(s, *to, what);
                if !row.displaced() && row.state != RowState::OffByDefault {
                    ops.extend(set(s, t, &gone));
                }
                ops
            }
        },
        Change::TurnOff => match (shipped, row.written) {
            (Some((w, false)), Some(from)) if w == row.what => {
                vec![Op::Remove { scope: s.clone(), trigger: from }]
            }
            (None, Some(trigger)) => vec![Op::Enable { scope: s.clone(), trigger, on: false }],
            _ => set(s, t, &gone),
        },
        Change::TurnOn => match (shipped, row.written) {
            (Some((w, true)), Some(_)) if w == row.what && !row.asleep => lib.way_home(s, t),
            (Some((w, _)), _) if w == row.what && !row.displaced() => set(s, t, &row.what),
            (_, Some(trigger)) => vec![Op::Enable { scope: s.clone(), trigger, on: true }],
            _ => lib.way_home(s, t),
        },
        Change::Reset => lib.way_home(s, t),
        Change::Delete => {
            row.written.map(|trigger| Op::Remove { scope: s.clone(), trigger }).into_iter().collect()
        }
    }
}

/// What Same Hands ships at a chord, and whether it ships switched on.
fn shipped_at(scope: &Scope, t: &Trigger, os: Os) -> Option<(What, bool)> {
    type Shipped = std::sync::OnceLock<Vec<(Scope, Trigger, What, bool)>>;
    static SHIPPED: [Shipped; Os::ALL.len()] = [const { Shipped::new() }; Os::ALL.len()];
    let all = SHIPPED[os as usize].get_or_init(|| {
        let lib = library("", os);
        lib.rows.into_iter().map(|r| (r.scope, r.trigger, r.what, r.state == RowState::On)).collect()
    });
    all.iter().find(|(s, x, _, _)| s == scope && x == t).map(|(_, _, w, on)| (w.clone(), *on))
}

/// What `new_text` (the file with the edit applied) breaks or changes for others. `editing` is the
/// row being edited, which does not clash with itself.
pub fn check(
    lib: &Library,
    new_text: &str,
    scope: &Scope,
    trigger: &Trigger,
    editing: Option<&Row>,
) -> Vec<Clash> {
    let keys = user_chord(trigger);
    let TriggerKey::Key(k) = trigger.key else { return Vec::new() };
    let held = trigger.roles.without(samehands_core::Role::Shift);
    if held.is_empty() && (k.class().is_text() || is_essential(k)) {
        let hold = match trigger.convention {
            Convention::Mac => "⌘, ⌥ or ⌃",
            Convention::Win => "Ctrl, Alt or the Windows key",
        };
        return vec![Clash::Refuse(format!("{keys} is needed for typing. Hold {hold} with it."))];
    }
    let mut out = Vec::new();
    let before = compile_live_problems(&lib.problems);
    let new = library(new_text, lib.host);
    for d in &new.problems {
        if before.contains(&(d.code, d.message.as_str())) {
            continue;
        }
        match d.code {
            "SH6002" => out.push(Clash::Refuse(if k == Key::KeyL {
                format!("Windows always locks the PC on {keys}, before any app sees it.")
            } else {
                format!("Windows keeps {keys} for itself.")
            })),
            "SH6005" => {
                out.push(Clash::Refuse(format!("No key on your keyboard is set to be part of {keys}.")));
            }
            "SH6003" => {
                out.push(Clash::Refuse(format!("{} cannot see the fn key.", lib.host.title())));
            }
            // Overriding a protected row in one app: allowed, but say so.
            "SH4005" => out.push(Clash::Warn(format!(
                "{keys} is reserved here to keep the app safe to use. Your shortcut replaces that."
            ))),
            _ if d.is_error() => {
                out.push(Clash::Refuse(format!(
                    "Same Hands cannot use this shortcut: {}.",
                    plain(&d.message)
                )));
            }
            _ => {}
        }
    }
    let on = |s: &Scope, t: &Trigger| {
        new.rows.iter().find(|r| r.scope == *s && r.trigger == *t && r.state == RowState::On)
    };
    if let Some(r) = on(scope, trigger).filter(|r| r.dead) {
        out.push(Clash::Refuse(format!("“{}” does not work in {}.", r.title, r.place)));
    }
    if let Some(e) = editing.filter(|e| e.state == RowState::On && !lib.covers(scope, &e.scope))
        && on(&e.scope, &e.trigger).is_none_or(|r| r.what != e.what)
    {
        out.push(Clash::Warn(match e.scope {
            Scope::Global => "It stops working in other apps.".into(),
            _ => format!("It stops working in {}.", e.place),
        }));
    }
    let same =
        |r: &Row| editing.is_some_and(|e| e.scope == r.scope && e.trigger == r.trigger && e.what == r.what);
    let live = lib.rows.iter().filter(|r| r.trigger == *trigger && r.state == RowState::On && !same(r));
    let moved_only = editing.is_some_and(|e| e.scope == *scope && e.trigger == *trigger);
    let (mut replaced, mut kept) = (Vec::new(), Vec::new());
    for r in live {
        if r.scope == *scope {
            out.push(Clash::Warn(format!("{keys} is “{}” now. Your shortcut replaces it.", r.title)));
        } else if *scope == Scope::Global && !moved_only {
            if r.protected || r.written.is_some() {
                kept.push(r.place.clone());
            } else {
                replaced.push(format!("“{}” in {}", r.title, r.place));
            }
        } else if r.scope == Scope::Global {
            let place = lib.place(scope);
            out.push(Clash::Warn(format!(
                "In {place} it replaces “{}”, which is on {keys} everywhere.",
                r.title
            )));
        }
    }
    if !replaced.is_empty() {
        out.push(Clash::Warn(format!("It also replaces {}.", list(&replaced))));
    }
    if !kept.is_empty() {
        let verb = if kept.len() == 1 { "keeps its" } else { "keep their" };
        out.push(Clash::Warn(format!("{} {verb} own use of {keys}.", list(&kept))));
    }
    out
}

fn compile_live_problems(d: &[Diag]) -> Vec<(&'static str, &str)> {
    d.iter().map(|d| (d.code, d.message.as_str())).collect()
}

fn plain(message: &str) -> String {
    message.replace(['`', '"'], "")
}

fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// The key caps of a row's chord, for drawing.
pub fn row_caps(r: &Row) -> Vec<String> {
    caps(&r.trigger)
}
