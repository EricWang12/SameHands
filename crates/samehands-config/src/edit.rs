//! Edits to the user's `samehands.toml` that keep the rest of the file as it is: comments, order and
//! spelling. Rows are found by what their chord means, not by how it is written. Pure (text in,
//! text out); the caller checks the result by compiling it and writes the file.

use crate::model::Scope;
use samehands_core::context::Matcher;
use samehands_core::{Convention, Key, Os, OutChord, Role, Trigger};
use toml_edit::{Array, Document, DocumentMut, InlineTable, Item, Table, TableLike, Value};

/// What a shortcut row does.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum NewValue {
    /// An action id of the catalog (or one of the user's).
    Action(String),
    /// A chord of the computer's own.
    Send(OutChord),
    /// Nothing reaches the computer.
    Block,
    /// No rule: the chord does what every other one without a rule does there.
    Unbind,
    /// The app gets the keys.
    Passthrough,
}

/// Which modifier keys do the shortcuts the user is used to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sides {
    Both,
    /// The keys right of the space bar are the computer's own.
    LeftOnly,
}

/// Where a keyboard made for one system has ⌘ and ⌥, or the Windows key and Alt, with the shortcuts of
/// the other.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    /// In the places of the keyboard these shortcuts come from.
    Copied,
    /// Every key is what it says: the Windows key is ⌘, and Alt is ⌥.
    AsPrinted,
}

/// The keys right of the space bar that `Sides` is about.
pub const RIGHT_KEYS: [Key; 3] = [Key::MetaRight, Key::AltRight, Key::ControlRight];

/// The parts of the keys that `Layout` is about if each is what it says, with their names in the file.
pub(crate) fn as_printed(habits: Convention) -> &'static [(Key, &'static str, Role)] {
    match habits {
        // Right of the space bar a Windows keyboard is what it says in every layout.
        Convention::Mac => &[(Key::MetaLeft, "lcmd", Role::Cmd), (Key::AltLeft, "lopt", Role::Opt)],
        Convention::Win => &[
            (Key::MetaLeft, "lwin", Role::Win),
            (Key::AltLeft, "lalt", Role::Opt),
            (Key::MetaRight, "rwin", Role::Win),
            (Key::AltRight, "ralt", Role::Opt),
        ],
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Op {
    /// Add the row, or change what it does (its other fields stay; it is switched on).
    Set { scope: Scope, trigger: Trigger, value: NewValue },
    /// Delete the row. Missing is fine.
    Remove { scope: Scope, trigger: Trigger },
    /// Give the row another chord or place, replacing a row already there. Its fields and comment move
    /// along.
    Move { scope: Scope, from: Trigger, into: Scope, to: Trigger },
    /// Switch the row off or on without deleting it (on also counts for `[rows] disable`).
    Enable { scope: Scope, trigger: Trigger, on: bool },
    /// The keyboard in use, by its id.
    Keyboard(String),
    /// Whose shortcuts the user is used to. The rows keep the spelling they have.
    Shortcuts(Convention),
    /// Which keys are the Windows key (empty = none).
    WindowsKey(Vec<Key>),
    /// Shortcuts on both sides of the space bar or only on the left.
    Sides(Sides),
    /// The places of ⌘ and ⌥, or of the Windows key and Alt, on a keyboard made for the other system.
    Layout(Layout),
    /// Describe an application, or a part of one, so that it can have rows of its own.
    AddApp { id: String, name: String, is: Matcher },
    /// Put an app into groups and take it out of others. An entry left with nothing but the
    /// description of the app goes.
    Groups { app: String, join: Vec<String>, leave: Vec<String> },
    /// Use an app's shipped rules, or treat it like an app nobody described.
    EnableApp { id: String, on: bool },
    /// Work on a keyboard, or leave it alone. The name is for whoever reads the file.
    Device { id: String, name: String, on: bool },
}

/// Why the text was left alone.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EditError {
    /// 1-based; 0 = the whole file.
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line > 0 {
            write!(f, "line {}: {}", self.line, self.message)
        } else {
            f.write_str(&self.message)
        }
    }
}

/// Keys of a row that say what it does.
const VALUE_KEYS: [&str; 11] =
    ["action", "send", "seq", "text", "launch", "open", "run", "menu", "args", "translate", "from"];

/// Apply `ops` in order, for someone who sits at `os`. On any error nothing is returned and the caller
/// keeps the old text.
pub fn apply(text: &str, ops: &[Op], os: Os) -> Result<String, EditError> {
    let crlf = text.contains("\r\n");
    let src = if crlf { text.replace("\r\n", "\n") } else { text.to_string() };
    let mut doc: DocumentMut = src.parse().map_err(|e: toml_edit::TomlError| EditError {
        line: e.span().map(|s| line_at(&src, s.start)).unwrap_or(0),
        message: e.message().trim().to_string(),
    })?;
    if doc.is_empty() {
        doc["version"] = toml_edit::value(1);
    }
    let conv = match doc.get("profile").and_then(|p| p.get("convention")).and_then(Item::as_str) {
        Some("win") => Convention::Win,
        _ => Convention::Mac,
    };
    let mut ed = Editor { doc, src: &src, conv, os: os.name() };
    for op in ops {
        ed.op(op)?;
    }
    let out = ed.doc.to_string();
    Ok(if crlf { out.replace('\n', "\r\n") } else { out })
}

/// 1-based line of `pos`; the end of the text counts as its last line that has something on it.
fn line_at(src: &str, pos: usize) -> usize {
    let pos = pos.min(src.trim_end().len());
    src[..pos].matches('\n').count() + 1
}

fn scope_path(scope: &Scope) -> Vec<String> {
    match scope {
        Scope::Global => vec!["bind".into()],
        Scope::Group(g) => vec!["group".into(), g.clone(), "bind".into()],
        Scope::App(a) => vec!["app".into(), a.clone(), "bind".into()],
    }
}

fn app_path(id: &str) -> [String; 2] {
    ["app".into(), id.into()]
}

/// A row taken out of its table: the item, with the comment that belongs to it.
struct Taken {
    item: Item,
    comment: String,
}

struct Editor<'a> {
    doc: DocumentMut,
    src: &'a str,
    conv: Convention,
    /// The computer the edits are for, as the file calls it.
    os: &'static str,
}

impl Editor<'_> {
    fn op(&mut self, op: &Op) -> Result<(), EditError> {
        match op {
            Op::Set { scope, trigger, value } => self.set(scope, trigger, value),
            Op::Remove { scope, trigger } => self.take(scope, trigger).map(|_| ()),
            Op::Move { scope, from, into, to } => {
                let path = scope_path(into);
                let there = self.spellings(&path, to)?;
                self.for_this_system(&path, &there)?;
                let Some(t) = self.take(scope, from)? else { return Ok(()) };
                self.take(into, to)?;
                self.put(into, to, t)
            }
            Op::Enable { scope, trigger, on } => self.enable(scope, trigger, *on),
            Op::Keyboard(id) => self.put_value(&["profile".into()], "keyboard", id.as_str().into()),
            Op::Shortcuts(c) => {
                let system = if *c == Convention::Win { "windows" } else { "mac" };
                self.put_value(&["profile".into()], "shortcuts", system.into())
            }
            Op::WindowsKey(keys) => {
                let v: Value = match keys.as_slice() {
                    [] => "none".into(),
                    [one] => one.code().into(),
                    many => Value::Array(many.iter().map(|k| k.code()).collect()),
                };
                self.put_value(&self.keyboard(), "windows_key", v)
            }
            Op::Sides(s) => self.sides(*s),
            Op::Layout(l) => self.layout(*l),
            Op::AddApp { id, name, is } => self.add_app(id, name, is),
            Op::Groups { app, join, leave } => self.groups(app, join, leave),
            Op::EnableApp { id, on } => self.enable_app(id, *on),
            Op::Device { id, name, on } => self.device(id, name, *on),
        }
    }

    /// The table at `path`, created on the way down when `create`.
    fn table(&mut self, path: &[String], create: bool) -> Result<Option<&mut dyn TableLike>, EditError> {
        let mut cur: &mut dyn TableLike = self.doc.as_table_mut();
        for (i, seg) in path.iter().enumerate() {
            if !cur.contains_key(seg) {
                if !create {
                    return Ok(None);
                }
                let mut t = Table::new();
                // `[app.chrome.bind]` alone, without empty `[app]` and `[app.chrome]` headers.
                t.set_implicit(i + 1 < path.len());
                cur.insert(seg, Item::Table(t));
            }
            let Some(next) = cur.get_mut(seg).and_then(Item::as_table_like_mut) else {
                return Err(EditError {
                    line: span_line(self.src, &path[..=i]),
                    message: format!("`{}` should be a table", path[..=i].join(".")),
                });
            };
            cur = next;
        }
        Ok(Some(cur))
    }

    /// The spellings under which the table at `path` holds `trigger`.
    fn spellings(&mut self, path: &[String], trigger: &Trigger) -> Result<Vec<String>, EditError> {
        let conv = self.conv;
        let Some(t) = self.table(path, false)? else { return Ok(Vec::new()) };
        Ok(t.iter()
            .filter(|(k, v)| !v.is_none() && Trigger::parse(k, conv).is_ok_and(|(x, _)| x == *trigger))
            .map(|(k, _)| k.to_string())
            .collect())
    }

    fn set(&mut self, scope: &Scope, trigger: &Trigger, value: &NewValue) -> Result<(), EditError> {
        let (path, os) = (scope_path(scope), self.os);
        let mut found = self.spellings(&path, trigger)?;
        self.for_this_system(&path, &found)?;
        let Some(key) = found.pop() else {
            let item = Item::Value(simple_value(value));
            return self.put(scope, trigger, Taken { item, comment: String::new() });
        };
        // Another spelling of the same chord would win or lose by its place in the file.
        for dup in found {
            self.take_key(&path, &dup)?;
        }
        let Some(item) = self.table(&path, false)?.and_then(|t| t.get_mut(&key)) else { return Ok(()) };
        let mut id = None;
        let own_lines = item.is_table();
        if let Some(row) = item.as_table_like_mut() {
            let (k, v) = field(value);
            // Notes beside what the row did stay beside what it does now.
            let notes = VALUE_KEYS.iter().find_map(|old| {
                Some((row.key(old)?.leaf_decor().clone(), row.get(old)?.as_value()?.decor().clone()))
            });
            for old in VALUE_KEYS.iter().filter(|old| **old != k) {
                row.remove(old);
            }
            match row.get_mut(k) {
                Some(there) => replace_value(there, v.into()),
                None => {
                    row.insert(k, toml_edit::value(v));
                    if let Some((above, beside)) = notes.filter(|_| own_lines) {
                        if let Some(mut key) = row.key_mut(k) {
                            *key.leaf_decor_mut() = above;
                        }
                        if let Some(value) = row.get_mut(k).and_then(Item::as_value_mut) {
                            *value.decor_mut() = beside;
                        }
                    }
                }
            }
            row.remove("enabled");
            id = row.get("id").and_then(Item::as_str).map(str::to_string);
            if let Some(on) = row.get_mut("on").and_then(Item::as_table_like_mut)
                && let Some(here) = on.get_mut(os).and_then(Item::as_table_like_mut)
            {
                for k in VALUE_KEYS.iter().chain(&["disabled"]) {
                    here.remove(k);
                }
                if here.is_empty() {
                    on.remove(os);
                }
                if on.is_empty() {
                    row.remove("on");
                }
            }
        } else {
            replace_value(item, simple_value(value));
        }
        self.not_disabled(id);
        Ok(())
    }

    /// Take a row's id off `[rows] disable`, which beats what the row itself says.
    fn not_disabled(&mut self, id: Option<String>) {
        let list = self.doc.get_mut("rows").and_then(|r| r.get_mut("disable")).and_then(Item::as_array_mut);
        if let (Some(id), Some(list)) = (id, list) {
            list.retain(|v| v.as_str() != Some(id.as_str()));
        }
    }

    /// A row kept for another system (`only = ["macos"]`) is not this app's to change, and TOML has no
    /// room for a second row under the same key.
    fn for_this_system(&mut self, path: &[String], keys: &[String]) -> Result<(), EditError> {
        let os = self.os;
        for key in keys {
            let Some(item) = self.table(path, false)?.and_then(|t| t.get(key)) else { continue };
            let elsewhere = match item.get("only") {
                Some(Item::Value(Value::Array(a))) => !a.iter().any(|v| v.as_str() == Some(os)),
                Some(v) => v.as_str().is_some_and(|s| s != os),
                None => false,
            };
            if elsewhere {
                let full: Vec<String> = path.iter().chain([key]).cloned().collect();
                return Err(EditError {
                    line: span_line(self.src, &full),
                    message: format!("\"{key}\" is already used there for another system only"),
                });
            }
        }
        Ok(())
    }

    fn enable(&mut self, scope: &Scope, trigger: &Trigger, on: bool) -> Result<(), EditError> {
        let path = scope_path(scope);
        for key in self.spellings(&path, trigger)? {
            let Some(item) = self.table(&path, false)?.and_then(|t| t.get_mut(&key)) else { continue };
            if let Some(row) = item.as_table_like_mut() {
                if on {
                    row.remove("enabled");
                    let id = row.get("id").and_then(Item::as_str).map(str::to_string);
                    self.not_disabled(id);
                } else {
                    row.insert("enabled", toml_edit::value(false));
                }
            } else if !on && let Some(action) = item.as_str().map(str::to_string) {
                let mut t = InlineTable::new();
                t.insert("action", action.into());
                t.insert("enabled", false.into());
                replace_value(item, Value::InlineTable(t));
            }
        }
        Ok(())
    }

    /// The table of the keyboard in use.
    fn keyboard(&self) -> Vec<String> {
        let id = self.doc.get("profile").and_then(|p| p.get("keyboard")).and_then(Item::as_str);
        vec!["keyboard".into(), id.unwrap_or("apple").into()]
    }

    /// Change the roles that the keyboard in use has with these shortcuts.
    fn roles(
        &mut self,
        habits: Convention,
        create: bool,
        change: impl FnOnce(&mut dyn TableLike),
    ) -> Result<(), EditError> {
        let name = if habits == Convention::Win { "win" } else { "mac" };
        let mut path = self.keyboard();
        path.extend(["roles".to_string(), name.to_string()]);
        let Some(t) = self.table(&path, create)? else { return Ok(()) };
        change(t);
        // No header without a row under it.
        if t.is_empty() {
            path.pop();
            if let Some(roles) = self.table(&path, false)? {
                roles.remove(name);
            }
        }
        Ok(())
    }

    fn sides(&mut self, sides: Sides) -> Result<(), EditError> {
        self.roles(Convention::Mac, sides == Sides::LeftOnly, |t| {
            for k in RIGHT_KEYS.map(Key::code) {
                let none = t.get(k).is_some_and(|v| v.get("role").unwrap_or(v).as_str() == Some("none"));
                match sides {
                    Sides::LeftOnly if !none => {
                        t.insert(k, toml_edit::value("none"));
                    }
                    Sides::Both if none => {
                        t.remove(k);
                    }
                    _ => {}
                }
            }
        })?;
        if sides == Sides::LeftOnly { self.not_windows_key(Key::MetaLeft) } else { Ok(()) }
    }

    fn layout(&mut self, layout: Layout) -> Result<(), EditError> {
        let shortcuts = self.doc.get("profile").and_then(|p| p.get("shortcuts")).and_then(Item::as_str);
        let habits = if shortcuts == Some("windows") { Convention::Win } else { Convention::Mac };
        self.roles(habits, layout == Layout::AsPrinted, |t| {
            for (key, role, _) in as_printed(habits) {
                match (layout, t.get_mut(key.code())) {
                    // As it ships.
                    (Layout::Copied, _) => {
                        t.remove(key.code());
                    }
                    (Layout::AsPrinted, Some(row)) => replace_value(row, (*role).into()),
                    (Layout::AsPrinted, None) => {
                        t.insert(key.code(), toml_edit::value(*role));
                    }
                }
            }
        })?;
        match (habits, layout) {
            (Convention::Mac, Layout::Copied) => self.not_windows_key(Key::AltLeft),
            (Convention::Mac, Layout::AsPrinted) => self.not_windows_key(Key::MetaLeft),
            (Convention::Win, _) => Ok(()),
        }
    }

    /// `key` is ⌘ now. If it was the only Windows key, the right one takes over.
    fn not_windows_key(&mut self, key: Key) -> Result<(), EditError> {
        let path = self.keyboard();
        let Some(item) = self.table(&path, false)?.and_then(|t| t.get_mut("windows_key")) else {
            return Ok(());
        };
        let is = |v: &Value| v.as_str().and_then(Key::from_name) == Some(key);
        let last = match item.as_value_mut() {
            Some(Value::Array(many)) if many.iter().any(is) => {
                many.retain(|v| !is(v));
                many.is_empty()
            }
            Some(one) => is(one),
            None => false,
        };
        if last {
            replace_value(item, Key::MetaRight.code().into());
        }
        Ok(())
    }

    /// Set `key` in the table at `path`, whose other settings stay.
    fn put_value(&mut self, path: &[String], key: &str, v: Value) -> Result<(), EditError> {
        let Some(t) = self.table(path, true)? else { return Ok(()) };
        match t.get_mut(key) {
            Some(item) => replace_value(item, v),
            None => {
                t.insert(key, Item::Value(v));
            }
        }
        Ok(())
    }

    fn add_app(&mut self, id: &str, name: &str, is: &Matcher) -> Result<(), EditError> {
        let (path, os) = (app_path(id), self.os);
        let described = |t: &dyn TableLike| t.get("match").is_some_and(|m| m.get(os).is_some());
        if self.table(&path, false)?.is_some_and(|t| described(t)) {
            return Ok(());
        }
        if let Some(t) = self.table(&path, true)? {
            t.insert("name", toml_edit::value(name));
        }
        let mut m = InlineTable::new();
        // A Mac knows an app by its bundle, where the others have a window class.
        let class = if os == Os::Macos.name() { "bundle_id" } else { "class" };
        let fields =
            [("exe", &is.exe), (class, &is.class), ("path", &is.path), ("focus_class", &is.focus_class)];
        for (field, is) in fields.into_iter().filter(|(_, is)| !is.is_empty()) {
            m.insert(field, Value::Array(is.iter().map(String::as_str).collect()));
        }
        let path = [path[0].clone(), path[1].clone(), "match".to_string()];
        if let Some(t) = self.table(&path, true)? {
            t.insert(os, Item::Value(Value::InlineTable(m)));
        }
        Ok(())
    }

    fn groups(&mut self, app: &str, join: &[String], leave: &[String]) -> Result<(), EditError> {
        let path = app_path(app);
        let Some(t) = self.table(&path, !join.is_empty())? else { return Ok(()) };
        if !t.contains_key("groups") {
            if join.is_empty() {
                return Ok(());
            }
            t.insert("groups", toml_edit::value(Array::new()));
        }
        let Some(list) = t.get_mut("groups").and_then(Item::as_array_mut) else {
            let line = span_line(self.src, &[&path[..], &["groups".to_string()]].concat());
            return Err(EditError { line, message: format!("`app.{app}.groups` should be a list") });
        };
        list.retain(|v| !leave.iter().any(|g| v.as_str() == Some(g)));
        for g in join {
            if !list.iter().any(|v| v.as_str() == Some(g)) {
                list.push(g.as_str());
            }
        }
        if list.is_empty() {
            t.remove("groups");
            if t.iter().all(|(k, _)| matches!(k, "name" | "match")) {
                self.take_key(&path[..1], app)?;
            }
            return self.tidy_app(&path);
        }
        Ok(())
    }

    fn enable_app(&mut self, id: &str, on: bool) -> Result<(), EditError> {
        let path = app_path(id);
        let Some(t) = self.table(&path, !on)? else { return Ok(()) };
        if on {
            t.remove("enabled");
            return self.tidy_app(&path);
        }
        match t.get_mut("enabled") {
            Some(item) => replace_value(item, false.into()),
            None => {
                t.insert("enabled", toml_edit::value(false));
            }
        }
        Ok(())
    }

    /// No `[app.<id>]` line without anything of its own under it, unless the user wrote a comment on it.
    fn tidy_app(&mut self, path: &[String; 2]) -> Result<(), EditError> {
        let app = self.table(&path[..1], false)?.and_then(|t| t.get_mut(&path[1])?.as_table_mut());
        if let Some(t) = app
            && t.get_values().is_empty()
            && raw(t.decor().prefix()).trim().is_empty()
        {
            t.set_implicit(true);
        }
        self.prune(path)
    }

    fn device(&mut self, id: &str, name: &str, on: bool) -> Result<(), EditError> {
        let devices = ["device".to_string()];
        // The user may have written it in capitals, or twice; the last one counts.
        let mut spelled: Vec<String> = match self.table(&devices, false)? {
            Some(t) => t.iter().map(|(k, _)| k.to_string()).collect(),
            None => Vec::new(),
        };
        spelled.retain(|k| k.eq_ignore_ascii_case(id));
        if on {
            return spelled.iter().try_for_each(|key| self.device_on(&devices, key));
        }
        let (key, new) = match spelled.pop() {
            Some(key) => (key, false),
            None => (id.to_string(), true),
        };
        let path = [devices[0].clone(), key];
        if new {
            self.put_value(&path, "name", name.into())?;
        }
        self.put_value(&path, "enabled", false.into())
    }

    fn device_on(&mut self, devices: &[String; 1], key: &str) -> Result<(), EditError> {
        let path = [devices[0].clone(), key.to_string()];
        let Some(t) = self.table(&path, false)? else { return Ok(()) };
        if t.remove("enabled").is_none() || t.iter().any(|(k, _)| k != "name") {
            return Ok(());
        }
        // Nothing but its name is left, and that was only there to say which one it is.
        let noted = |i: &Item| i.as_table().is_some_and(|t| !raw(t.decor().prefix()).trim().is_empty());
        if self.table(devices, false)?.and_then(|t| t.get(key)).is_some_and(noted) {
            return Ok(());
        }
        self.take_key(devices, key)?;
        // The line above it, if there was nothing else in it.
        let Some(t) = self.table(&[], false)? else { return Ok(()) };
        if t.get(&devices[0]).and_then(Item::as_table).is_some_and(|t| t.is_empty() && t.is_implicit()) {
            t.remove(&devices[0]);
        }
        Ok(())
    }

    /// Insert a row at the end of its table.
    fn put(&mut self, scope: &Scope, trigger: &Trigger, row: Taken) -> Result<(), EditError> {
        // A file made for other shortcuts reads its rows as those.
        let whose = match trigger.convention {
            c if c == self.conv => "",
            Convention::Mac => "mac:",
            Convention::Win => "win:",
        };
        let key = format!("{whose}{}", trigger.canonical());
        let Some(t) = self.table(&scope_path(scope), true)? else { return Ok(()) };
        let is_table = row.item.is_table();
        t.insert(&key, row.item);
        if row.comment.is_empty() {
            return Ok(());
        }
        if is_table {
            if let Some(tab) = t.get_mut(&key).and_then(Item::as_table_mut) {
                tab.decor_mut().set_prefix(format!("\n{}", row.comment));
            }
        } else if let Some(mut k) = t.key_mut(&key) {
            k.leaf_decor_mut().set_prefix(row.comment);
        }
        Ok(())
    }

    /// Take every row for `trigger` out of `scope`; returns the one that was in effect (the last).
    fn take(&mut self, scope: &Scope, trigger: &Trigger) -> Result<Option<Taken>, EditError> {
        let path = scope_path(scope);
        let mut last = None;
        for key in self.spellings(&path, trigger)? {
            last = self.take_key(&path, &key)?;
        }
        if last.is_some() {
            self.prune(&path)?;
        }
        Ok(last)
    }

    fn take_key(&mut self, path: &[String], key: &str) -> Result<Option<Taken>, EditError> {
        let Some(t) = self.table(path, false)? else { return Ok(None) };
        let Some((k, item)) = t.get_key_value(key) else { return Ok(None) };
        let (prefix, position) = match item {
            Item::Table(tab) if !tab.is_dotted() => (raw(tab.decor().prefix()), first_position(item)),
            _ => (raw(k.leaf_decor().prefix()), None),
        };
        let (kept, comment) = split_comment(&prefix);
        // The next simple row of the same table inherits notes that are not about this row.
        let next = t
            .iter()
            .skip_while(|(k, _)| *k != key)
            .skip(1)
            .find(|(_, v)| v.is_value())
            .map(|(k, _)| k.to_string());
        let item = t.remove(key).unwrap_or(Item::None);
        if !kept.trim().is_empty() {
            match (position, next) {
                (None, Some(n)) => {
                    if let Some(mut nk) = t.key_mut(&n) {
                        let own = raw(nk.leaf_decor().prefix());
                        nk.leaf_decor_mut().set_prefix(format!("{kept}{own}"));
                    }
                }
                (pos, _) => {
                    let after = match pos {
                        Some(p) => p,
                        None => self.position_of(path),
                    };
                    self.hand_on(after, &kept);
                }
            }
        }
        Ok(Some(Taken { item, comment }))
    }

    /// Drop a table this edit emptied (`[app.chrome.bind]`), unless the user wrote a comment on it.
    fn prune(&mut self, path: &[String]) -> Result<(), EditError> {
        for depth in (1..=path.len()).rev() {
            let (parent, seg) = (&path[..depth - 1], &path[depth - 1]);
            if path.len() == 1 {
                return Ok(()); // the user's own [bind] stays
            }
            let Some(t) = self.table(parent, false)? else { return Ok(()) };
            let bare = t.get(seg).and_then(Item::as_table).is_some_and(|t| {
                t.is_empty()
                    && raw(t.decor().prefix()).trim().is_empty()
                    && raw(t.decor().suffix()).trim().is_empty()
            });
            if !bare {
                return Ok(());
            }
            t.remove(seg);
        }
        Ok(())
    }

    fn position_of(&mut self, path: &[String]) -> isize {
        let mut item: &Item = self.doc.as_item();
        for seg in path {
            match item.get(seg.as_str()) {
                Some(i) => item = i,
                None => return 0,
            }
        }
        item.as_table().and_then(Table::position).unwrap_or(0)
    }

    /// Put `text` in front of whatever table comes after `position`, or at the end of the file.
    fn hand_on(&mut self, position: isize, text: &str) {
        let next = next_position(self.doc.as_table(), position);
        if let Some(t) = next.and_then(|p| table_at(self.doc.as_table_mut(), p)) {
            let own = raw(t.decor().prefix());
            t.decor_mut().set_prefix(format!("{text}{own}"));
        } else {
            let own = raw(Some(self.doc.trailing()));
            self.doc.set_trailing(format!("{text}{own}"));
        }
    }
}

fn span_line(src: &str, path: &[String]) -> usize {
    let Ok(doc) = Document::parse(src) else { return 0 };
    let mut item: &Item = doc.as_item();
    for seg in path {
        match item.get(seg.as_str()) {
            Some(i) => item = i,
            None => return 0,
        }
    }
    item.span().map(|s| line_at(src, s.start)).unwrap_or(0)
}

fn raw(r: Option<&toml_edit::RawString>) -> String {
    r.and_then(|r| r.as_str()).unwrap_or("").to_string()
}

/// Split what precedes a row into notes that stand on their own (up to the last blank line) and the
/// comment directly above the row, which belongs to it.
fn split_comment(prefix: &str) -> (String, String) {
    let lines: Vec<&str> = prefix.split_inclusive('\n').collect();
    let own = lines.iter().rev().take_while(|l| !l.trim().is_empty()).count();
    let (kept, comment) = lines.split_at(lines.len() - own);
    (kept.concat(), comment.concat())
}

fn first_position(item: &Item) -> Option<isize> {
    let t = item.as_table()?;
    t.position().or_else(|| t.iter().filter_map(|(_, i)| first_position(i)).min())
}

fn next_position(t: &Table, after: isize) -> Option<isize> {
    t.iter()
        .filter_map(|(_, i)| i.as_table())
        .flat_map(|c| c.position().filter(|p| *p > after).into_iter().chain(next_position(c, after)))
        .min()
}

fn table_at(t: &mut Table, position: isize) -> Option<&mut Table> {
    for (_, i) in t.iter_mut() {
        if let Some(c) = i.as_table_mut() {
            if c.position() == Some(position) {
                return Some(c);
            }
            if let Some(found) = table_at(c, position) {
                return Some(found);
            }
        }
    }
    None
}

/// Replace a value but keep the spacing and the comment after it.
fn replace_value(item: &mut Item, mut v: Value) {
    if let Some(old) = item.as_value() {
        *v.decor_mut() = old.decor().clone();
    }
    *item = Item::Value(v);
}

fn field(v: &NewValue) -> (&'static str, String) {
    match v {
        NewValue::Action(id) => ("action", id.clone()),
        NewValue::Send(c) => ("send", format!("{}:{}", c.os.name(), c.canonical())),
        NewValue::Block => ("action", "block".into()),
        NewValue::Unbind => ("action", "unbind".into()),
        NewValue::Passthrough => ("action", "passthrough".into()),
    }
}

fn simple_value(v: &NewValue) -> Value {
    let (key, text) = field(v);
    if key == "action" {
        return text.into();
    }
    let mut t = InlineTable::new();
    t.insert(key, text.into());
    Value::InlineTable(t)
}
