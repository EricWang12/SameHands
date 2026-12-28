//! The settings app's list of terminals, the places where ⌘C copies and never stops a program: what
//! is on it, what a click into a window would add, and the file edits behind both. Pure.

use crate::compile::CompileOutput;
use crate::edit::Op;
use crate::labels::{os_chord, passes_as};
use crate::model::{FileKind, FileModel, Scope};
use crate::shortcuts::{Library, Place};
use samehands_core::binding::Binding;
use samehands_core::context::{AppFacts, Matcher};
use samehands_core::keymap::ctx_flags;
use samehands_core::role::{RoleSide, SideReq, SideSet};
use samehands_core::{Convention, Key, Os, OutChord, Role, RoleSet, Side, Trigger, TriggerKey};

/// The text field of xterm.js, which most terminals inside other apps are built on.
const XTERM: &str = "xterm-helper-textarea";
/// Same Hands' own groups for terminals (`data/catalog/apps/core.toml`).
const ANY: &str = "terminals";
const INSIDE: &str = "app-terminals";
const SHIFT_C: &str = "ctrl-shift-c-terminals";
const CONTROL: &str = "literal-control";

/// A program Same Hands treats as a terminal, or would if the user had not switched it off.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Terminal {
    pub id: String,
    pub name: String,
    /// Its program files, lower case. None for the console window, which any program can open. Outside
    /// Windows, where a window says which app it belongs to, that name.
    pub exes: Vec<String>,
    /// The terminal is only a part of the app's window.
    pub inside: bool,
    /// What the computer gets for ⌘C there now: "Ctrl+Insert".
    pub copies_with: String,
    pub on: bool,
    /// The user put it on the list.
    pub yours: bool,
}

/// The window in front, and the control in it that has the keyboard.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Front {
    /// "Kiro".
    pub name: String,
    /// "kiro.exe". May be missing where the window's class says it all.
    pub exe: String,
    pub class: String,
    /// The class names of the control; empty when the app does not say.
    pub control: String,
    /// The control is one of a web page, or of an app built like one.
    pub page: bool,
    /// The computer knows the program as a web browser.
    pub browser: bool,
}

/// What the place is that the user clicked into.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Spot {
    /// On the list already, by its id.
    Listed(String),
    /// A terminal that can be told from the rest of its window.
    Terminal,
    /// A control with a type of its own. Only the user knows whether it is a terminal.
    Part,
    /// Nothing tells the parts of this window apart.
    Whole,
    /// A web page.
    Page,
    /// Another computer, which gets the keys as they are.
    Remote,
}

/// An app with a description for this computer, as the last file that has one gives it.
pub(crate) struct Described {
    pub id: String,
    pub name: String,
    pub matchers: Vec<Matcher>,
}

pub(crate) fn described(models: &[FileModel], os: Os) -> Vec<Described> {
    let mut out: Vec<Described> = Vec::new();
    for a in models.iter().flat_map(|m| m.apps_on(os)) {
        let i = out.iter().position(|x| x.id == a.id).unwrap_or_else(|| {
            out.push(Described { id: a.id.clone(), name: a.id.clone(), matchers: Vec::new() });
            out.len() - 1
        });
        if let Some(name) = &a.name {
            out[i].name.clone_from(name);
        }
        if let Some(m) = a.matchers.get(os) {
            out[i].matchers = m.iter().filter(|m| !m.is_inert()).cloned().collect();
        }
    }
    out.retain(|a| !a.matchers.is_empty());
    out
}

pub(crate) fn list(models: &[FileModel], apps: &[Described], out: &CompileOutput) -> Vec<Terminal> {
    let groups = || models.iter().flat_map(|m| &m.groups);
    let is_terminal =
        |g: &String| groups().any(|x| x.id == *g && x.traits.iter().flatten().any(|t| t == "terminal"));
    let puts = |m: &FileModel, id: &str| {
        m.apps_on(out.config.host).any(|a| a.id == id && a.groups.iter().any(is_terminal))
            || m.groups.iter().any(|g| g.add.iter().any(|a| a == id) && is_terminal(&g.id))
    };
    let mut all: Vec<Terminal> = apps
        .iter()
        .filter(|a| models.iter().any(|m| puts(m, &a.id)))
        .map(|a| {
            let (context, _, flags, label) = out.config.resolver.resolve(&facts(&a.matchers[0]));
            Terminal {
                id: a.id.clone(),
                name: a.name.clone(),
                exes: files(&a.matchers, out.config.host),
                inside: a.matchers.iter().all(|m| !m.focus_class.is_empty()),
                copies_with: copies_with(out, context),
                on: label == a.id && flags & ctx_flags::TERMINAL != 0,
                yours: !models.iter().any(|m| m.kind == FileKind::Builtin && puts(m, &a.id)),
            }
        })
        .collect();
    all.sort_by_key(|t| t.name.to_lowercase());
    all
}

/// What tells the windows of an app: its program files, or outside Windows the name they carry.
fn files(matchers: &[Matcher], os: Os) -> Vec<String> {
    let of =
        |m: &Matcher| if os != Os::Windows && m.exe.is_empty() { m.class.clone() } else { m.exe.clone() };
    matchers.iter().flat_map(of).collect()
}

/// A window the matcher is for.
fn facts(m: &Matcher) -> AppFacts {
    let first = |v: &[String]| v.first().cloned().unwrap_or_default();
    AppFacts {
        exe_name: first(&m.exe),
        // A pattern matches itself.
        exe_path: first(&m.path),
        window_class: first(&m.class),
        focus_class: first(&m.focus_class),
        elevated: false,
    }
}

/// What the engine makes of ⌘C in a context.
fn copies_with(out: &CompileOutput, context: u16) -> String {
    let (km, os, roles) = (&out.config.keymap, out.config.host, RoleSet::EMPTY.with(Role::Cmd));
    let table = km.context(context);
    let mut held = SideSet::default();
    held.insert(RoleSide::new(Role::Cmd, Side::Left));
    let rule = table.lookup(Key::KeyC, roles, held).filter(|b| !km.binding(*b).is_empty());
    match km.binding(rule.unwrap_or(table.fallback[roles.index()])) {
        Binding::Keys { strokes, .. } => {
            let chords = strokes.iter().map(|s| os_chord(&OutChord { os, mods: s.mods, key: s.key }));
            chords.collect::<Vec<_>>().join(", then ")
        }
        Binding::Native | Binding::Materialize { .. } => {
            let key = TriggerKey::Key(Key::KeyC);
            let c = passes_as(&Trigger { convention: Convention::Mac, roles, sides: SideReq::ANY, key }, os);
            c.map(|c| os_chord(&c)).unwrap_or_default()
        }
        Binding::Swallow => "Nothing".into(),
        _ => "Something else".into(),
    }
}

impl Front {
    /// What an id can be made of.
    fn id(&self) -> String {
        if self.exe.is_empty() { self.class.clone() } else { self.exe.clone() }
    }

    fn facts(&self) -> AppFacts {
        AppFacts {
            exe_name: self.exe.to_lowercase(),
            window_class: self.class.clone(),
            focus_class: self.control.clone(),
            ..AppFacts::default()
        }
    }

    /// What tells its windows from those of other apps. A program file says little outside Windows, where
    /// many apps share one that runs them.
    fn description(&self, os: Os) -> Matcher {
        if os == Os::Windows || self.class.is_empty() {
            return Matcher { exe: vec![self.exe.clone()], ..Matcher::default() };
        }
        Matcher { class: vec![self.class.clone()], ..Matcher::default() }
    }

    /// The name that tells the control from others, where there is one.
    fn kind(&self) -> Option<&str> {
        let mut names = self.control.split_ascii_whitespace();
        if names.clone().any(|n| n == XTERM) {
            return Some(XTERM);
        }
        // The classes of a web page are about looks, and a window is no part of itself.
        names.next().filter(|n| !self.page && self.control != self.class && !made_up(n))
    }
}

/// Some toolkits name their controls anew at every start ("Afx:00400000:b:00010003"), so the name
/// would never be seen again. The number in it gives it away.
fn made_up(class: &str) -> bool {
    class
        .split(|c: char| !c.is_ascii_hexdigit())
        .any(|n| n.len() >= 6 && n.contains(|c: char| c.is_ascii_digit()))
}

impl Library {
    /// The programs whose `Spot` is clear whatever has the keyboard: browsers and remote desktops.
    pub fn clear_exes(&self) -> Vec<String> {
        self.browsers().chain(&self.left_alone).cloned().collect()
    }

    fn browsers(&self) -> impl Iterator<Item = &String> {
        self.places_in("browsers").flat_map(|p| &p.exes)
    }

    fn places_in(&self, group: &str) -> impl Iterator<Item = &Place> {
        let group = Scope::Group(group.into());
        self.places.iter().filter(move |p| p.groups.contains(&group))
    }

    /// Whether the window belongs to one of the apps that `which` says yes to.
    fn is_one_of(&self, f: &AppFacts, which: impl Fn(&str) -> bool) -> bool {
        self.apps.iter().any(|a| which(&a.id) && a.matchers.iter().any(|m| m.matches(f)))
    }

    /// Whether there is a word about this app already.
    pub fn knows(&self, f: &Front) -> bool {
        let f = f.facts();
        let exes = self.places.iter().flat_map(|p| &p.exes).chain(&self.left_alone);
        exes.into_iter().any(|exe| *exe == f.exe_name)
            || self.apps.iter().any(|a| a.matchers.iter().any(|m| m.focus_class.is_empty() && m.matches(&f)))
    }

    pub fn spot(&self, f: &Front) -> Spot {
        let facts = f.facts();
        let here = |t: &&Terminal| {
            self.apps.iter().any(|a| a.id == t.id && a.matchers.iter().any(|m| m.matches(&facts)))
        };
        if let Some(t) = self.terminals.iter().find(here) {
            return Spot::Listed(t.id.clone());
        }
        if self.left_alone.contains(&facts.exe_name)
            || self.is_one_of(&facts, |id| self.alone.iter().any(|x| x == id))
        {
            return Spot::Remote;
        }
        let browser = |id: &str| self.places_in("browsers").any(|p| p.scope == Scope::App(id.into()));
        if f.browser || self.browsers().any(|exe| *exe == facts.exe_name) || self.is_one_of(&facts, browser) {
            return Spot::Page;
        }
        let beside = |t: &&Terminal| t.inside && t.exes.contains(&facts.exe_name);
        match (f.kind(), self.terminals.iter().find(beside)) {
            (Some(XTERM), _) => Spot::Terminal,
            (_, Some(t)) => Spot::Listed(t.id.clone()),
            (Some(_), _) => Spot::Part,
            (None, _) => Spot::Whole,
        }
    }

    /// The edits that put a place on the list: the control with the keyboard, or the whole window
    /// where nothing tells its parts apart.
    pub fn plan_terminal(&self, f: &Front) -> Vec<Op> {
        let facts = f.facts();
        let control = f.kind().map(String::from);
        let known = self.apps.iter().find(|a| {
            a.matchers.iter().any(|m| m.focus_class.is_empty() == control.is_none() && m.matches(&facts))
        });
        let mut groups = vec![ANY, CONTROL];
        let (mut id, mut name) = (f.id(), f.name.clone());
        let mut is = f.description(self.host);
        if let Some(control) = &control {
            groups.insert(1, INSIDE);
            id = format!("{}-terminal", stem(&id));
            name.push_str(": terminal");
            is.focus_class = vec![control.clone()];
        }
        let (id, first) = match known {
            Some(a) => (a.id.clone(), Op::EnableApp { id: a.id.clone(), on: true }),
            None => {
                let id = self.new_id(&id);
                (id.clone(), Op::AddApp { id, name, is })
            }
        };
        vec![
            first,
            Op::Groups { app: id, join: groups.into_iter().map(String::from).collect(), leave: vec![] },
        ]
    }

    /// The edit that describes an app for rows of its own, and the id it gets.
    pub fn plan_app(&self, f: &Front) -> (String, Op) {
        let id = self.new_id(&f.id());
        (id.clone(), Op::AddApp { id, name: f.name.clone(), is: f.description(self.host) })
    }

    /// An id for an app that has none yet, from its program file.
    pub fn new_id(&self, exe: &str) -> String {
        let stem = stem(exe).to_lowercase();
        let words: Vec<&str> =
            stem.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
        let base = if words.is_empty() {
            format!("app-{:x}", exe.chars().fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(c as u32)))
        } else {
            words.join("-")
        };
        std::iter::once(base.clone())
            .chain((2..).map(|n| format!("{base}-{n}")))
            .find(|id| !self.ids.contains(id))
            .unwrap_or(base)
    }
}

fn stem(exe: &str) -> &str {
    exe.strip_suffix(".exe").unwrap_or(exe)
}

impl Terminal {
    pub fn plan_switch(&self, on: bool) -> Vec<Op> {
        vec![Op::EnableApp { id: self.id.clone(), on }]
    }

    /// Copy with Ctrl+Shift+C and paste with Ctrl+Shift+V, or with Ctrl+Insert and Shift+Insert.
    pub fn plan_copy(&self, shift_c: bool) -> Vec<Op> {
        let (mut join, mut leave) = (vec![SHIFT_C.to_string()], Vec::new());
        if !shift_c {
            std::mem::swap(&mut join, &mut leave);
        }
        vec![Op::Groups { app: self.id.clone(), join, leave }]
    }

    /// For one the user added. Shortcuts of its own stay.
    pub fn plan_remove(&self) -> Vec<Op> {
        let leave = [ANY, INSIDE, SHIFT_C, CONTROL].map(String::from).into();
        let groups = Op::Groups { app: self.id.clone(), join: Vec::new(), leave };
        vec![Op::EnableApp { id: self.id.clone(), on: true }, groups]
    }
}
