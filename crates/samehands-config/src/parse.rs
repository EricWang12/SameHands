//! Compile stages 2-4: TOML syntax (all errors at once), structure (each entry converted alone,
//! unknown keys reported), semantics (chords, ids). Failure granularity per config-spec §10.1.

use crate::diag::{Diag, LineIndex, Severity, did_you_mean};
use crate::model::*;
use samehands_core::binding::{FireOn, Repeat};
use samehands_core::chord::{ChordError, ChordNotes, parse_roles};
use samehands_core::context::Matcher;
use samehands_core::keymap::ContextMode;
use samehands_core::mods::{ModClass, OutMods};
use samehands_core::role::{Role, RoleSide, Side};
use samehands_core::{Convention, Key, Os, OutChord, Trigger};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

type V<'i> = Spanned<DeValue<'i>>;

/// Schema major version this build reads.
pub const SCHEMA_VERSION: i64 = 1;

const TOP_KEYS: &[&str] = &[
    "version", "requires", "machine", "defaults", "rows", "profile", "settings", "engine", "safety",
    "keyboard", "device", "bind", "group", "app", "action", "session", "host", "reserved",
];

pub struct Parser<'a> {
    file: usize,
    name: String,
    kind: FileKind,
    li: LineIndex,
    diags: &'a mut Vec<Diag>,
    ordinal: &'a mut u32,
    convention: Convention,
    output_os: Os,
}

fn get<'a, 'i>(t: &'a DeTable<'i>, key: &str) -> Option<&'a V<'i>> {
    t.iter().find(|(k, _)| k.get_ref().as_ref() == key).map(|(_, v)| v)
}

fn str_of<'a>(v: &'a V<'_>) -> Option<&'a str> {
    v.get_ref().as_str()
}

fn int_of(v: &V<'_>) -> Option<i64> {
    match v.get_ref() {
        DeValue::Integer(i) => i64::from_str_radix(&i.as_str().replace('_', ""), i.radix()).ok(),
        _ => None,
    }
}

fn bool_of(v: &V<'_>) -> Option<bool> {
    v.get_ref().as_bool()
}

fn table_of<'a, 'i>(v: &'a V<'i>) -> Option<&'a DeTable<'i>> {
    v.get_ref().as_table()
}

fn array_of<'a, 'i>(v: &'a V<'i>) -> Option<&'a [V<'i>]> {
    v.get_ref().as_array().map(|a| &a[..])
}

fn type_name(v: &V<'_>) -> &'static str {
    match v.get_ref() {
        DeValue::String(_) => "a string",
        DeValue::Integer(_) => "an integer",
        DeValue::Float(_) => "a float",
        DeValue::Boolean(_) => "a boolean",
        DeValue::Datetime(_) => "a datetime",
        DeValue::Array(_) => "an array",
        DeValue::Table(_) => "a table",
    }
}

impl<'a> Parser<'a> {
    pub fn new(file: usize, src: &SourceFile, diags: &'a mut Vec<Diag>, ordinal: &'a mut u32) -> Parser<'a> {
        Parser {
            file,
            name: src.name.clone(),
            kind: src.kind,
            li: LineIndex::new(&src.text),
            diags,
            ordinal,
            convention: Convention::Mac,
            output_os: Os::Macos,
        }
    }

    fn origin(&self, span: &std::ops::Range<usize>) -> Origin {
        let (line, col) = self.li.pos(span.start);
        Origin { file: self.file, line, col }
    }

    fn d(
        &mut self,
        code: &'static str,
        sev: Severity,
        msg: impl Into<String>,
        span: &std::ops::Range<usize>,
    ) {
        let pos = self.li.pos(span.start);
        let d = Diag::new(code, sev, msg).at(&self.name, pos);
        self.diags.push(d);
    }

    fn dfix(
        &mut self,
        code: &'static str,
        sev: Severity,
        msg: impl Into<String>,
        span: &std::ops::Range<usize>,
        fix: impl Into<String>,
    ) {
        let pos = self.li.pos(span.start);
        let d = Diag::new(code, sev, msg).at(&self.name, pos).with_fix(fix);
        self.diags.push(d);
    }

    fn type_err(&mut self, path: &str, expected: &str, v: &V<'_>) {
        let msg = format!("`{path}` must be {expected}, found {}", type_name(v));
        self.d("SH2001", Severity::Error, msg, &v.span());
    }

    fn unknown(&mut self, path: &str, key: &Spanned<std::borrow::Cow<'_, str>>, known: &[&str]) {
        let k = key.get_ref().as_ref();
        let msg = match did_you_mean(k, known.iter().copied()) {
            Some(s) => format!("unknown key `{k}` in {path} (did you mean `{s}`?)"),
            None => format!("unknown key `{k}` in {path}"),
        };
        self.d("SH2002", Severity::Warning, msg, &key.span());
    }

    fn str_list(&mut self, path: &str, v: &V<'_>) -> Option<Vec<String>> {
        match v.get_ref() {
            DeValue::Array(a) => {
                let mut out = Vec::new();
                for item in a.iter() {
                    match str_of(item) {
                        Some(s) => out.push(s.to_string()),
                        None => {
                            self.type_err(path, "an array of strings", item);
                            return None;
                        }
                    }
                }
                Some(out)
            }
            DeValue::String(s) => Some(vec![s.to_string()]),
            _ => {
                self.type_err(path, "an array of strings", v);
                None
            }
        }
    }

    fn u32_val(&mut self, path: &str, v: &V<'_>) -> Option<u32> {
        match int_of(v) {
            Some(i) if (0..=u32::MAX as i64).contains(&i) => Some(i as u32),
            _ => {
                self.type_err(path, "a non-negative integer", v);
                None
            }
        }
    }

    fn bool_val(&mut self, path: &str, v: &V<'_>) -> Option<bool> {
        match bool_of(v) {
            Some(b) => Some(b),
            None => {
                self.type_err(path, "true or false", v);
                None
            }
        }
    }

    fn enum_val<'s>(&mut self, path: &str, v: &'s V<'_>, allowed: &[&str]) -> Option<&'s str> {
        match str_of(v) {
            Some(s) if allowed.contains(&s) => Some(s),
            Some(s) => {
                let msg = format!("`{path}` = \"{s}\" is not one of {}", allowed.join(", "));
                self.d("SH2001", Severity::Error, msg, &v.span());
                None
            }
            None => {
                self.type_err(path, &format!("one of {}", allowed.join(", ")), v);
                None
            }
        }
    }

    fn key_code(&mut self, path: &str, v: &V<'_>) -> Option<Key> {
        let Some(s) = str_of(v) else {
            self.type_err(path, "a key code", v);
            return None;
        };
        self.key_name(path, s, &v.span())
    }

    fn key_name(&mut self, path: &str, s: &str, span: &std::ops::Range<usize>) -> Option<Key> {
        match Key::from_name(s) {
            Some(k) => Some(k),
            None => {
                let msg = match did_you_mean(s, Key::all_names()) {
                    Some(m) => format!("`{path}`: unknown key `{s}` (did you mean `{m}`?)"),
                    None => format!("`{path}`: unknown key `{s}`"),
                };
                self.d("SH3001", Severity::Error, msg, span);
                None
            }
        }
    }

    fn chord_err(&mut self, what: &str, s: &str, e: &ChordError, span: &std::ops::Range<usize>) {
        let mut msg = format!("{what} \"{s}\": {e}");
        if let ChordError::UnknownKey(k) = e
            && let Some(m) = did_you_mean(k, Key::all_names())
        {
            msg.push_str(&format!(" (did you mean `{m}`?)"));
        }
        self.d("SH3001", Severity::Error, msg, span);
    }

    fn chord_notes(&mut self, n: ChordNotes, span: &std::ops::Range<usize>) {
        if n.mac_delete {
            self.dfix(
                "SH3006",
                Severity::Warning,
                "`delete` in a mac chord is forward delete",
                span,
                "write `backspace` for the Mac delete key, or `forwarddelete` to silence this",
            );
        }
        if n.os_alias_prefix {
            self.d(
                "SH3007",
                Severity::Info,
                "`mac:`/`win:` prefix on an output is read as `macos:`/`windows:`",
                span,
            );
        }
    }

    fn out_chord(
        &mut self,
        what: &str,
        s: &str,
        default_os: Os,
        span: &std::ops::Range<usize>,
    ) -> Option<OutChord> {
        match OutChord::parse(s, default_os) {
            Ok((c, n)) => {
                self.chord_notes(n, span);
                Some(c)
            }
            Err(e) => {
                self.chord_err(what, s, &e, span);
                None
            }
        }
    }

    // --------------------------------------------------------------------------------------------

    pub fn parse(mut self, text: &str) -> FileModel {
        let mut m = FileModel::empty(self.file, self.kind);
        let (root, errors) = DeTable::parse_recoverable(text);
        if !errors.is_empty() {
            for e in &errors {
                let span = e.span().unwrap_or(0..0);
                self.d("SH1001", Severity::Error, format!("TOML syntax error: {}", e.message()), &span);
            }
            m.rejected = true;
            return m;
        }
        let root = root.into_inner();

        // version (file granularity)
        match get(&root, "version") {
            Some(v) => {
                match int_of(v) {
                    Some(SCHEMA_VERSION) => {}
                    Some(n) => {
                        self.d(
                        "SH2005",
                        Severity::Error,
                        format!("schema version {n} is not supported (this build reads version {SCHEMA_VERSION})"),
                        &v.span(),
                    );
                        m.rejected = true;
                        return m;
                    }
                    None => {
                        self.type_err("version", "an integer", v);
                        m.rejected = true;
                        return m;
                    }
                }
            }
            None => {
                self.dfix(
                    "SH2005",
                    Severity::Error,
                    "missing `version`",
                    &(0..0),
                    "add `version = 1` as the first line",
                );
                m.rejected = true;
                return m;
            }
        }
        if let Some(v) = get(&root, "requires") {
            match str_of(v) {
                Some(req) if requirement_met(req, samehands_core::VERSION) => {}
                Some(req) => {
                    let msg =
                        format!("this file requires Same Hands {req}; this is {}", samehands_core::VERSION);
                    self.d("SH2006", Severity::Error, msg, &v.span());
                    m.rejected = true;
                    return m;
                }
                None => self.type_err("requires", "a version requirement string", v),
            }
        }

        if self.kind == FileKind::Local {
            for (k, v) in root.iter() {
                match k.get_ref().as_ref() {
                    "version" => {}
                    "machine_id" => {}
                    "overlay" => m.overlay = str_of(v).map(str::to_string),
                    "config_root" => m.config_root = str_of(v).map(str::to_string),
                    "shell" => {}
                    _ => self.unknown(
                        "local machine.toml",
                        k,
                        &["version", "machine_id", "overlay", "config_root"],
                    ),
                }
            }
            return m;
        }

        // [profile] first: convention and output_os govern the file's bindings.
        if let Some(v) = get(&root, "profile") {
            match table_of(v) {
                Some(t) => self.parse_profile(t, &mut m),
                None => self.type_err("profile", "a table", v),
            }
        }
        self.convention = m.convention;
        self.output_os = m.output_os;

        for (k, v) in root.iter() {
            let key = k.get_ref().as_ref();
            match key {
                "version" | "requires" | "profile" => {}
                "machine" => {
                    if self.kind != FileKind::Machine {
                        self.d(
                            "SH2010",
                            Severity::Warning,
                            "`[machine]` belongs in a machine overlay",
                            &k.span(),
                        );
                    }
                }
                "defaults" => {}
                "rows" => self.parse_rows(v, &mut m),
                "settings" => self.parse_settings(v, &mut m),
                "engine" => self.parse_engine(v, &mut m),
                "safety" => self.parse_safety(v, &mut m),
                "keyboard" => self.parse_keyboards(v, &mut m),
                "device" => self.parse_devices(v, &mut m),
                "bind" => {
                    if let Some(t) = self.table_or_err("bind", v) {
                        self.parse_bind_table(Scope::Global, t, &mut m);
                    }
                }
                "group" => self.parse_groups(v, &mut m),
                "app" => self.parse_apps(v, &mut m),
                "action" => self.parse_actions(v, &mut m),
                "session" => self.parse_sessions(v, &mut m),
                "host" | "reserved" if self.kind != FileKind::Builtin => {
                    self.d("SH2002", Severity::Warning, format!("`{key}` is built-in host data"), &k.span());
                }
                "host" => self.parse_host(v, &mut m),
                "reserved" => self.parse_reserved(v, &mut m),
                _ => self.unknown("the top level", k, TOP_KEYS),
            }
        }
        m
    }

    fn table_or_err<'v, 'i>(&mut self, path: &str, v: &'v V<'i>) -> Option<&'v DeTable<'i>> {
        let t = table_of(v);
        if t.is_none() {
            self.type_err(path, "a table", v);
        }
        t
    }

    fn parse_profile(&mut self, t: &DeTable<'_>, m: &mut FileModel) {
        let mut output_os_set = false;
        for (k, v) in t.iter() {
            match k.get_ref().as_ref() {
                "shortcuts" => {
                    m.profile.shortcuts = self
                        .enum_val("profile.shortcuts", v, &["mac", "windows"])
                        .map(|s| if s == "windows" { Convention::Win } else { Convention::Mac });
                }
                "convention" => match self.enum_val("profile.convention", v, &["mac", "win"]) {
                    Some("mac") => m.convention = Convention::Mac,
                    Some(_) => m.convention = Convention::Win,
                    None => m.bindings_disabled = true,
                },
                "output_os" => match self.enum_val("profile.output_os", v, &["macos", "windows", "linux"]) {
                    Some(s) => {
                        m.output_os = Os::parse(s).unwrap_or(Os::Macos);
                        output_os_set = true;
                    }
                    None => m.bindings_disabled = true,
                },
                "keyboard" => match str_of(v) {
                    Some(s) => m.profile.keyboard = Some(s.to_string()),
                    None => self.type_err("profile.keyboard", "a keyboard id", v),
                },
                "disable_tags" => m.profile.disable_tags = self.str_list("profile.disable_tags", v),
                "unbound" => {
                    if let Some(ut) = self.table_or_err("profile.unbound", v) {
                        m.profile.unbound = self.parse_unbound("profile.unbound", ut);
                    }
                }
                "id" | "title" => {
                    if self.kind != FileKind::Builtin {
                        // Accepted (imported profiles in M2); no effect in user files.
                    }
                }
                _ => self.unknown(
                    "[profile]",
                    k,
                    &[
                        "shortcuts",
                        "convention",
                        "output_os",
                        "keyboard",
                        "disable_tags",
                        "unbound",
                        "id",
                        "title",
                    ],
                ),
            }
        }
        if !output_os_set {
            m.output_os = match m.convention {
                Convention::Mac => Os::Macos,
                Convention::Win => Os::Windows,
            };
        }
    }

    fn parse_unbound(&mut self, path: &str, t: &DeTable<'_>) -> SlotPolicies {
        let mut p = SlotPolicies::default();
        for (k, v) in t.iter() {
            let slot = k.get_ref().as_ref();
            let policy = match (slot, v.get_ref()) {
                (_, DeValue::String(s)) => match (slot, s.as_ref()) {
                    ("win", "passthrough") => Some(SlotPolicy::Passthrough),
                    ("win", "block") => Some(SlotPolicy::Block),
                    ("win", _) => None,
                    ("ambiguous", "block") => Some(SlotPolicy::Block),
                    ("ambiguous", "notify") => Some(SlotPolicy::Notify),
                    ("ambiguous", "passthrough") => Some(SlotPolicy::Passthrough),
                    ("ambiguous", _) => None,
                    (_, "translate") => Some(SlotPolicy::Translate),
                    (_, "passthrough") => Some(SlotPolicy::Passthrough),
                    (_, "block") => Some(SlotPolicy::Block),
                    _ => None,
                },
                ("win" | "ambiguous", _) => None,
                (_, DeValue::Table(mt)) => match get(mt, "materialize").and_then(str_of) {
                    Some(s) => parse_mods_out(s)
                        .map(|(os, mods)| SlotPolicy::Materialize(os.unwrap_or(Os::Windows), mods)),
                    None => None,
                },
                _ => None,
            };
            let combo = parse_roles(slot);
            if combo.is_none() && !["cmd", "opt", "ctrl", "fn", "win", "ambiguous"].contains(&slot) {
                self.unknown(path, k, &["cmd", "opt", "ctrl", "fn", "win", "ambiguous", "shift+cmd"]);
                continue;
            }
            match policy {
                Some(pol) if combo.is_some() => p.combos.extend(combo.map(|roles| (roles, pol))),
                Some(pol) => match slot {
                    "cmd" => p.cmd = Some(pol),
                    "opt" => p.opt = Some(pol),
                    "ctrl" => p.ctrl = Some(pol),
                    "fn" => p.fn_ = Some(pol),
                    "win" => p.win = Some(pol),
                    _ => p.ambiguous = Some(pol),
                },
                None => {
                    let msg =
                        format!("`{path}.{slot}` has an invalid policy; the lower layer's value is kept");
                    self.d("SH2001", Severity::Error, msg, &v.span());
                }
            }
        }
        p
    }

    fn parse_rows(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("rows", v) else { return };
        for (k, v) in t.iter() {
            let which = k.get_ref().as_ref();
            if which != "enable" && which != "disable" {
                self.unknown("[rows]", k, &["enable", "disable"]);
                continue;
            }
            let Some(arr) = array_of(v) else {
                self.type_err(&format!("rows.{which}"), "an array of row ids", v);
                continue;
            };
            for item in arr {
                match str_of(item) {
                    Some(id) => {
                        let o = self.origin(&item.span());
                        if which == "enable" {
                            m.rows_enable.push((id.to_string(), o));
                        } else {
                            m.rows_disable.push((id.to_string(), o));
                        }
                    }
                    None => self.type_err(&format!("rows.{which}"), "an array of row ids", item),
                }
            }
        }
    }

    fn parse_settings(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("settings", v) else { return };
        for (k, v) in t.iter() {
            let key = k.get_ref().as_ref();
            let path = format!("settings.{key}");
            match key {
                "keys" => {
                    m.settings.keys_position =
                        self.enum_val(&path, v, &["layout", "position"]).map(|s| s == "position")
                }
                "degraded_notice" => {
                    m.settings.degraded_notice =
                        self.enum_val(&path, v, &["once", "always", "never"]).map(str::to_string)
                }
                "macro_max_steps" => m.settings.macro_max_steps = self.u32_val(&path, v),
                "macro_max_text" => m.settings.macro_max_text = self.u32_val(&path, v),
                "macro_max_wait_ms" => m.settings.macro_max_wait_ms = self.u32_val(&path, v),
                "macro_max_duration_ms" => m.settings.macro_max_duration_ms = self.u32_val(&path, v),
                "apply_min_confidence" | "hide_mode" => {} // M2 keys, accepted
                _ => self.unknown(
                    "[settings]",
                    k,
                    &[
                        "keys",
                        "degraded_notice",
                        "macro_max_steps",
                        "macro_max_text",
                        "macro_max_wait_ms",
                        "macro_max_duration_ms",
                        "apply_min_confidence",
                        "hide_mode",
                    ],
                ),
            }
        }
    }

    fn parse_engine(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("engine", v) else { return };
        for (osk, ov) in t.iter() {
            let Some(os) = self.os_name("[engine]", osk) else { continue };
            if os == Os::Macos {
                continue;
            }
            let table = format!("engine.{}", os.name());
            let Some(et) = self.table_or_err(&table, ov) else { continue };
            // Windows' own; there is nothing like it on Linux.
            let windows_only =
                ["mask_vk", "foreign_injected", "powertoys_kbm", "echo_timeout_min_ms"].as_slice();
            let known = ["option_tap", "mask_engine_releases", "mask_bare_modifier_release"].as_slice();
            let mut e = EnginePart::default();
            for (k, v) in et.iter() {
                let key = k.get_ref().as_ref();
                let path = format!("{table}.{key}");
                let o = self.origin(&v.span());
                match key {
                    key if os != Os::Windows && windows_only.contains(&key) => {
                        self.unknown(&format!("[{table}]"), k, known)
                    }
                    "mask_vk" => match int_of(v) {
                        Some(n) if (1..=255).contains(&n) && n != 0x07 => e.mask_vk = Some((n as u8, o)),
                        Some(_) => self.d(
                            "SH2001",
                            Severity::Error,
                            "`engine.windows.mask_vk` must be 1-255 and not 0x07 (the Game Bar key)",
                            &v.span(),
                        ),
                        None => self.type_err(&path, "an integer", v),
                    },
                    "option_tap" => {
                        e.option_tap_alt = self.enum_val(&path, v, &["none", "alt"]).map(|s| s == "alt")
                    }
                    "mask_engine_releases" => {
                        e.mask_engine_releases = self.bool_val(&path, v).map(|b| (b, o));
                    }
                    "mask_bare_modifier_release" => {
                        e.mask_bare_modifier_release = self.bool_val(&path, v).map(|b| (b, o));
                    }
                    "foreign_injected" => {
                        e.foreign_injected_pass =
                            self.enum_val(&path, v, &["pass", "translate"]).map(|s| s == "pass")
                    }
                    "powertoys_kbm" => {
                        e.powertoys_kbm_active =
                            self.enum_val(&path, v, &["shadow", "active"]).map(|s| s == "active")
                    }
                    "echo_timeout_min_ms" => e.echo_timeout_min_ms = self.u32_val(&path, v),
                    _ if os == Os::Windows => {
                        self.unknown(&format!("[{table}]"), k, &[known, windows_only].concat())
                    }
                    _ => self.unknown(&format!("[{table}]"), k, known),
                }
            }
            m.engine.set(os, Some(e));
        }
    }

    fn parse_safety(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("safety", v) else { return };
        for (k, v) in t.iter() {
            let key = k.get_ref().as_ref();
            let path = format!("safety.{key}");
            match key {
                "panic_chords" => {
                    let Some(arr) = array_of(v) else {
                        self.type_err(&path, "an array of key-code arrays", v);
                        continue;
                    };
                    let mut chords = Vec::new();
                    let mut ok = true;
                    for c in arr {
                        let Some(keys) = array_of(c) else {
                            self.type_err(&path, "an array of key-code arrays", c);
                            ok = false;
                            break;
                        };
                        let mut ch = Vec::new();
                        for kv in keys {
                            match self.key_code(&path, kv) {
                                Some(k) => ch.push(k),
                                None => ok = false,
                            }
                        }
                        if ch.is_empty() || ch.len() > 4 {
                            self.d("SH9002", Severity::Error, "a panic chord has 1 to 4 keys", &c.span());
                            ok = false;
                        }
                        chords.push(ch);
                    }
                    if ok {
                        m.safety.panic_chords = Some((chords, self.origin(&v.span())));
                    }
                }
                "second_press_pause" => m.safety.second_press_pause = self.bool_val(&path, v),
                "window_ms" => m.safety.window_ms = self.u32_val(&path, v),
                "allow_no_panic_chord" => m.safety.allow_no_panic_chord = self.bool_val(&path, v),
                _ => self.unknown(
                    "[safety]",
                    k,
                    &["panic_chords", "second_press_pause", "window_ms", "allow_no_panic_chord"],
                ),
            }
        }
    }

    fn parse_keyboards(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("keyboard", v) else { return };
        for (idk, kv) in t.iter() {
            let id = idk.get_ref().to_string();
            let Some(kt) = self.table_or_err(&format!("keyboard.{id}"), kv) else { continue };
            let mut part =
                KeyboardPart { id: id.clone(), origin: self.origin(&idk.span()), ..Default::default() };
            for (k, v) in kt.iter() {
                let key = k.get_ref().as_ref();
                let path = format!("keyboard.{id}.{key}");
                match key {
                    "name" => part.name = str_of(v).map(str::to_string),
                    "physical_layout" => {
                        if let Some(s) = self.enum_val(&path, v, &["ansi", "iso", "jis"])
                            && s != "ansi"
                        {
                            self.d("SH2001", Severity::Info, "ISO and JIS layouts arrive in M3", &v.span());
                        }
                    }
                    "windows_key" => {
                        let o = self.origin(&v.span());
                        match v.get_ref() {
                            DeValue::String(s) if s.as_ref() == "none" => {
                                part.windows_key = Some((vec![], o))
                            }
                            DeValue::String(s) => {
                                let s = s.to_string();
                                if let Some(k) = self.key_name(&path, &s, &v.span()) {
                                    part.windows_key = Some((vec![k], o));
                                } else if let Some(d) = self.diags.last_mut() {
                                    d.code = "SH3011"; // an unknown `windows_key` is SH3011
                                }
                            }
                            DeValue::Array(a) => {
                                let mut keys = Vec::new();
                                let mut ok = true;
                                for item in a.iter() {
                                    match self.key_code(&path, item) {
                                        Some(k) => keys.push(k),
                                        None => ok = false,
                                    }
                                }
                                if ok {
                                    part.windows_key = Some((keys, o));
                                }
                            }
                            _ => self.type_err(&path, "a key code, an array of key codes, or \"none\"", v),
                        }
                    }
                    "below_hook" => {
                        part.below_hook_off = self.enum_val(&path, v, &["auto", "off"]).map(|s| s == "off")
                    }
                    "detect" | "altgr" | "labels" | "host_fixups" => {}
                    "roles" => {
                        let Some(rt) = self.table_or_err(&path, v) else { continue };
                        for (convk, cv) in rt.iter() {
                            let win = match convk.get_ref().as_ref() {
                                "mac" => false,
                                "win" => true,
                                _ => {
                                    self.unknown(&path, convk, &["mac", "win"]);
                                    continue;
                                }
                            };
                            let path = format!("{path}.{}", convk.get_ref());
                            let Some(mt) = self.table_or_err(&path, cv) else { continue };
                            for (codek, rv) in mt.iter() {
                                let code = codek.get_ref().to_string();
                                let Some(key) = self.key_name(&path, &code, &codek.span()) else {
                                    continue;
                                };
                                let (role_s, unsafe_ok) = match rv.get_ref() {
                                    DeValue::String(s) => (s.to_string(), false),
                                    DeValue::Table(rtab) => {
                                        let u = get(rtab, "unsafe_ok").and_then(bool_of).unwrap_or(false);
                                        if u {
                                            self.d(
                                                "SH9004",
                                                Severity::Warning,
                                                format!("role of {code} uses unsafe_ok = true"),
                                                &rv.span(),
                                            );
                                        }
                                        (get(rtab, "role").and_then(str_of).unwrap_or("").to_string(), u)
                                    }
                                    _ => {
                                        self.type_err(&format!("{path}.{code}"), "a role name", rv);
                                        continue;
                                    }
                                };
                                if !win && matches!(role_s.as_str(), "win" | "lwin" | "rwin") {
                                    self.dfix(
                                        "SH3011",
                                        Severity::Error,
                                        "the Windows-key role is not set in a roles table",
                                        &rv.span(),
                                        format!("add \"{code}\" to `windows_key`"),
                                    );
                                    continue;
                                }
                                let role = match (role_s.as_str(), win) {
                                    ("none", _) => None,
                                    (s, true) => win_role(s),
                                    ("fn", false) => Some(RoleSide::new(Role::Fn, Side::Left)),
                                    (s, false) => RoleSide::parse(s),
                                };
                                if role.is_none() && role_s != "none" {
                                    let names = if win {
                                        "lctrl, rctrl, lwin, rwin, lalt, ralt, lshift, rshift or none"
                                    } else {
                                        "lcmd, rcmd, lopt, ropt, lctrl, rctrl, lshift, rshift, fn or none"
                                    };
                                    let msg = format!("unknown role `{role_s}` (use {names})");
                                    self.d("SH2001", Severity::Error, msg, &rv.span());
                                    continue;
                                }
                                let row = (key, role, unsafe_ok, self.origin(&codek.span()));
                                if win { part.roles_win.push(row) } else { part.roles_mac.push(row) }
                            }
                        }
                    }
                    "policy" => {
                        let Some(pt) = self.table_or_err(&path, v) else { continue };
                        for (pk, pv) in pt.iter() {
                            let p2 = format!("{path}.{}", pk.get_ref());
                            match pk.get_ref().as_ref() {
                                "option" => {
                                    part.option_native =
                                        self.enum_val(&p2, pv, &["lazy", "native"]).map(|s| s == "native")
                                }
                                "tap_timeout_ms" => part.tap_timeout_ms = self.u32_val(&p2, pv),
                                "cmd_scan" => {
                                    part.cmd_scan_left = self
                                        .enum_val(&p2, pv, &["ControlRight", "ControlLeft"])
                                        .map(|s| s == "ControlLeft")
                                }
                                _ => self.unknown(&path, pk, &["option", "tap_timeout_ms", "cmd_scan"]),
                            }
                        }
                    }
                    "invisible" => {
                        let Some(it) = self.table_or_err(&path, v) else { continue };
                        for (osk, w) in it.iter() {
                            let Some(os) = self.os_name(&path, osk) else { continue };
                            if let Some(list) = self.str_list(&format!("{path}.{}", os.name()), w) {
                                let keys: Vec<Key> =
                                    list.iter().filter_map(|s| self.key_name(&path, s, &w.span())).collect();
                                part.invisible.set(os, Some(keys));
                            }
                        }
                    }
                    "remap" => {
                        let Some(rt) = self.table_or_err(&path, v) else { continue };
                        for (sk, sv) in rt.iter() {
                            let src = sk.get_ref().to_string();
                            let Some(from) = self.key_name(&path, &src, &sk.span()) else { continue };
                            let (to_s, unsafe_ok) = match sv.get_ref() {
                                DeValue::String(s) => (s.to_string(), false),
                                DeValue::Table(t2) => {
                                    let u = get(t2, "unsafe_ok").and_then(bool_of).unwrap_or(false);
                                    if u {
                                        self.d(
                                            "SH9004",
                                            Severity::Warning,
                                            format!("remap of {src} uses unsafe_ok = true"),
                                            &sv.span(),
                                        );
                                    }
                                    (get(t2, "to").and_then(str_of).unwrap_or("").to_string(), u)
                                }
                                _ => {
                                    self.type_err(&format!("{path}.{src}"), "a key code or \"none\"", sv);
                                    continue;
                                }
                            };
                            let o = self.origin(&sk.span());
                            let target = if to_s == "none" {
                                RemapTarget::Disabled
                            } else {
                                match self.key_name(&format!("{path}.{src}"), &to_s, &sv.span()) {
                                    Some(t) if t == from => RemapTarget::Clear,
                                    Some(t) => RemapTarget::To(t),
                                    None => continue,
                                }
                            };
                            part.remap.push((from, target, unsafe_ok, o));
                        }
                    }
                    _ => self.unknown(
                        &format!("[keyboard.{id}]"),
                        k,
                        &[
                            "name",
                            "physical_layout",
                            "windows_key",
                            "below_hook",
                            "detect",
                            "altgr",
                            "roles",
                            "policy",
                            "invisible",
                            "labels",
                            "host_fixups",
                            "remap",
                        ],
                    ),
                }
            }
            m.keyboards.push(part);
        }
    }

    fn parse_devices(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("device", v) else { return };
        for (idk, dv) in t.iter() {
            let path = format!("device.\"{}\"", idk.get_ref());
            let Some(dt) = self.table_or_err(&path, dv) else { continue };
            let id = idk.get_ref().to_string();
            let mut part = DevicePart { id, enabled: None, origin: self.origin(&idk.span()) };
            for (k, v) in dt.iter() {
                match k.get_ref().as_ref() {
                    "name" => {}
                    "enabled" => part.enabled = self.bool_val(&format!("{path}.enabled"), v),
                    _ => self.unknown(&format!("[{path}]"), k, &["name", "enabled"]),
                }
            }
            m.devices.push(part);
        }
    }

    // ---- bindings -------------------------------------------------------------------------------

    fn parse_bind_table(&mut self, scope: Scope, t: &DeTable<'_>, m: &mut FileModel) {
        for (k, v) in t.iter() {
            let trig_s = k.get_ref().to_string();
            let span = k.span();
            *self.ordinal += 1;
            let ordinal = *self.ordinal;
            let trigger = match Trigger::parse(&trig_s, self.convention) {
                Ok((t, n)) => {
                    self.chord_notes(n, &span);
                    t
                }
                Err(e) => {
                    self.chord_err("trigger", &trig_s, &e, &span);
                    continue;
                }
            };
            let mut e = BindEntry {
                origin: self.origin(&span),
                layer: self.kind.layer(),
                builtin: self.kind == FileKind::Builtin,
                ordinal,
                scope: scope.clone(),
                trigger,
                value: BindValue::Unbind,
                only: None,
                on: PerOs::default(),
                enabled: true,
                tags: Vec::new(),
                id: None,
                note: None,
                protect: false,
                repeat: None,
                unsafe_ok: false,
                disabled: m.bindings_disabled,
            };
            match v.get_ref() {
                DeValue::String(s) => e.value = word_value(s),
                DeValue::Table(bt) => {
                    if !self.parse_bind_fields(&trig_s, bt, &mut e) {
                        e.disabled = true;
                    }
                }
                _ => {
                    self.type_err(&format!("binding \"{trig_s}\""), "an action id or a table", v);
                    continue;
                }
            }
            m.bindings.push(e);
        }
    }

    /// Returns false when the entry must be disabled.
    fn parse_bind_fields(&mut self, trig: &str, bt: &DeTable<'_>, e: &mut BindEntry) -> bool {
        const KNOWN: &[&str] = &[
            "action",
            "args",
            "send",
            "translate",
            "from",
            "seq",
            "text",
            "launch",
            "open",
            "run",
            "run_on",
            "menu",
            "only",
            "on",
            "enabled",
            "tags",
            "id",
            "note",
            "repeat",
            "keys",
            "unsafe_ok",
            "protect",
            "source",
            "when",
        ];
        let mut ok = true;
        let mut forms = 0;
        let mut value: Option<BindValue> = None;
        let mut on_oses: Vec<(Os, std::ops::Range<usize>)> = Vec::new();
        for (k, v) in bt.iter() {
            let key = k.get_ref().as_ref();
            let path = format!("binding \"{trig}\".{key}");
            match key {
                "action" | "send" | "seq" | "text" | "launch" | "open" | "run" | "menu" => {
                    forms += 1;
                    match self.value_form(trig, key, v) {
                        Some(val) => value = Some(val),
                        None => ok = false,
                    }
                }
                "note" => e.note = v.get_ref().as_str().map(str::to_string),
                "args" | "translate" | "from" | "run_on" | "keys" => {}
                "only" => {
                    if let Some(list) = self.str_list(&path, v) {
                        let mut oses = Vec::new();
                        for s in list {
                            match Os::parse(&s) {
                                Some(o) => oses.push(o),
                                None => {
                                    self.d(
                                        "SH2001",
                                        Severity::Error,
                                        format!("unknown OS `{s}` in `only`"),
                                        &v.span(),
                                    );
                                    ok = false;
                                }
                            }
                        }
                        e.only = Some(oses);
                    } else {
                        ok = false;
                    }
                }
                "on" => {
                    let Some(ot) = self.table_or_err(&path, v) else {
                        ok = false;
                        continue;
                    };
                    for (osk, osv) in ot.iter() {
                        let os_name = osk.get_ref().to_string();
                        let Some(target_os) = self.os_name(&path, osk) else {
                            ok = false;
                            continue;
                        };
                        let Some(ost) = self.table_or_err(&format!("{path}.{os_name}"), osv) else {
                            ok = false;
                            continue;
                        };
                        let mut on = OnOs::default();
                        let mut on_forms = 0;
                        for (ok2, ov2) in ost.iter() {
                            let k2 = ok2.get_ref().as_ref();
                            match k2 {
                                "trigger" => match str_of(ov2) {
                                    Some(s) => match Trigger::parse(s, self.convention) {
                                        Ok((t, _)) => on.trigger = Some(t),
                                        Err(err) => {
                                            self.chord_err("on.trigger", s, &err, &ov2.span());
                                            ok = false;
                                        }
                                    },
                                    None => {
                                        self.type_err("on.trigger", "a chord", ov2);
                                        ok = false;
                                    }
                                },
                                "disabled" => on.disabled = bool_of(ov2).unwrap_or(false),
                                "action" | "send" | "seq" | "text" | "launch" | "open" | "run" | "menu" => {
                                    on_forms += 1;
                                    let saved = self.output_os;
                                    self.output_os = target_os;
                                    let val = self.value_form(trig, k2, ov2);
                                    self.output_os = saved;
                                    match val {
                                        Some(val) => on.value = Some(val),
                                        None => ok = false,
                                    }
                                }
                                "args" | "translate" | "from" | "note" => {}
                                _ => {
                                    self.d(
                                        "SH2003",
                                        Severity::Warning,
                                        format!(
                                            "unknown key `{k2}` in {path}.{os_name}: the entry is disabled"
                                        ),
                                        &ok2.span(),
                                    );
                                    ok = false;
                                }
                            }
                        }
                        if on_forms > 1 {
                            self.d(
                                "SH2009",
                                Severity::Error,
                                format!("{path}.{os_name} has several value forms"),
                                &osk.span(),
                            );
                            ok = false;
                        }
                        on_oses.push((target_os, osk.span()));
                        e.on.set(target_os, Some(on));
                    }
                }
                "enabled" => e.enabled = bool_of(v).unwrap_or(true),
                "tags" => e.tags = self.str_list(&path, v).unwrap_or_default(),
                "id" => e.id = str_of(v).map(str::to_string),
                "repeat" => {
                    e.repeat = match self.enum_val(&path, v, &["repeat", "once"]) {
                        Some("repeat") => Some(Repeat::Native),
                        Some(_) => Some(Repeat::Once),
                        None => None,
                    }
                }
                "unsafe_ok" => {
                    e.unsafe_ok = bool_of(v).unwrap_or(false);
                    if e.unsafe_ok {
                        self.d(
                            "SH9004",
                            Severity::Warning,
                            format!("binding \"{trig}\" uses unsafe_ok = true"),
                            &k.span(),
                        );
                    }
                }
                "protect" | "source" => {
                    if self.kind != FileKind::Builtin {
                        self.d(
                            "SH3013",
                            Severity::Warning,
                            format!("`{key}` is only meaningful in built-in data; ignored"),
                            &k.span(),
                        );
                    } else if key == "protect" {
                        e.protect = bool_of(v).unwrap_or(false);
                    }
                }
                "when" => {
                    self.d(
                        "SH2003",
                        Severity::Warning,
                        "`when` (focus conditions) is reserved for M3: the entry is disabled",
                        &k.span(),
                    );
                    ok = false;
                }
                _ => {
                    let hint = did_you_mean(key, KNOWN.iter().copied())
                        .map(|s| format!(" (did you mean `{s}`?)"))
                        .unwrap_or_default();
                    self.d(
                        "SH2003",
                        Severity::Warning,
                        format!("unknown key `{key}` in binding \"{trig}\": the entry is disabled{hint}"),
                        &k.span(),
                    );
                    ok = false;
                }
            }
        }
        if let Some(only) = &e.only {
            for (os, span) in &on_oses {
                if !only.contains(os) {
                    self.d(
                        "SH2004",
                        Severity::Warning,
                        format!("on.{} names an OS that `only` excludes: the override is ignored", os.name()),
                        span,
                    );
                    e.on.set(*os, None);
                }
            }
        }
        if forms != 1 {
            if forms == 0 && e.on.values().any(|o| o.value.is_some()) {
                // Only outputs for named systems: the entry exists for those only.
                e.value = BindValue::Inert("no default output");
                return ok;
            }
            self.d(
                "SH2009",
                Severity::Error,
                format!("binding \"{trig}\" needs exactly one of action, send, seq, text (found {forms})"),
                &(0..0),
            );
            if let Some(d) = self.diags.last_mut() {
                d.line = e.origin.line;
                d.col = e.origin.col;
            }
            return false;
        }
        if let Some(v) = value {
            e.value = v;
        }
        ok
    }

    fn value_form(&mut self, trig: &str, key: &str, v: &V<'_>) -> Option<BindValue> {
        match key {
            "action" => match str_of(v) {
                Some(s) => Some(word_value(s)),
                None => {
                    self.type_err(&format!("binding \"{trig}\".action"), "an action id", v);
                    None
                }
            },
            "send" => {
                let s = str_of(v)?;
                self.out_chord("send", s, self.output_os, &v.span()).map(BindValue::Send)
            }
            "text" => match str_of(v) {
                Some(s) => Some(BindValue::Text(s.to_string())),
                None => {
                    self.type_err("text", "a string", v);
                    None
                }
            },
            "seq" => self.seq_steps(trig, v, self.output_os).map(BindValue::Seq),
            "menu" => Some(BindValue::Inert("menu")),
            _ => {
                self.d(
                    "SH3015",
                    Severity::Warning,
                    format!("`{key}` (launch, open, run) arrives in M2 with per-machine trust: the entry is disabled"),
                    &v.span(),
                );
                Some(BindValue::Inert("launch"))
            }
        }
    }

    fn seq_steps(&mut self, trig: &str, v: &V<'_>, os: Os) -> Option<Vec<SeqStep>> {
        let Some(arr) = array_of(v) else {
            self.type_err(&format!("binding \"{trig}\".seq"), "an array of steps", v);
            return None;
        };
        let mut steps = Vec::new();
        for item in arr {
            match item.get_ref() {
                DeValue::String(s) => {
                    let s = s.to_string();
                    steps.push(SeqStep::Chord(self.out_chord("seq step", &s, os, &item.span())?));
                }
                DeValue::Table(t) => {
                    if let Some(a) = get(t, "action").and_then(str_of) {
                        steps.push(SeqStep::Action(a.to_string()));
                    } else if let Some(tx) = get(t, "text").and_then(str_of) {
                        steps.push(SeqStep::Text(tx.to_string()));
                    } else if let Some(w) = get(t, "wait_ms") {
                        steps.push(SeqStep::Wait(self.u32_val("seq wait_ms", w)?));
                    } else {
                        self.d(
                            "SH2001",
                            Severity::Error,
                            "a seq step is a chord, { action = ... }, { text = ... } or { wait_ms = ... }",
                            &item.span(),
                        );
                        return None;
                    }
                }
                _ => {
                    self.type_err("seq step", "a chord string or a table", item);
                    return None;
                }
            }
        }
        Some(steps)
    }

    // ---- groups and apps ----------------------------------------------------------------------

    /// The name of an operating system as a key.
    fn os_name(&mut self, path: &str, k: &Spanned<std::borrow::Cow<'_, str>>) -> Option<Os> {
        let os = Os::parse(k.get_ref());
        if os.is_none() {
            self.unknown(path, k, &["windows", "macos", "linux"]);
        }
        os
    }

    /// One matcher table: fields AND, list values OR.
    fn parse_one_matcher(
        &mut self,
        path: &str,
        os: Os,
        mt: &DeTable<'_>,
        span: &std::ops::Range<usize>,
    ) -> Matcher {
        let mut m = Matcher::default();
        for (fk, fv) in mt.iter() {
            let field = fk.get_ref().as_ref();
            let list = self.str_list(&format!("{path}.{field}"), fv).unwrap_or_default();
            match field {
                "exe" => m.exe = list.into_iter().map(|s| s.to_ascii_lowercase()).collect(),
                // The same app is "Code" in one desktop session and "code" in another.
                "class" if os == Os::Linux => m.class = list.into_iter().map(|s| s.to_lowercase()).collect(),
                "class" => m.class = list,
                // A Mac knows an app by this name, where the others have a window class.
                "bundle_id" if os == Os::Macos => m.class = list,
                "path" => {
                    m.path = list.into_iter().map(|s| s.to_ascii_lowercase().replace('\\', "/")).collect()
                }
                "focus_class" => m.focus_class = list,
                "aumid" | "package_family" | "product" | "title" => {} // M2
                _ => self.unknown(path, fk, &["exe", "class", "path", "focus_class"]),
            }
        }
        if m.is_inert() {
            self.d(
                "SH3018",
                Severity::Warning,
                format!("{path} has no exe, class or path: it matches nothing"),
                span,
            );
        }
        m
    }

    /// `[… .match]`: per OS a matcher table, or an array of matcher tables (OR).
    fn parse_matcher(&mut self, path: &str, v: &V<'_>) -> PerOs<Vec<Matcher>> {
        let mut out = PerOs::default();
        let Some(t) = self.table_or_err(path, v) else { return out };
        for (osk, ov) in t.iter() {
            let Some(os) = self.os_name(path, osk) else { continue };
            let p = format!("{path}.{}", os.name());
            let list = match ov.get_ref() {
                DeValue::Table(mt) => vec![self.parse_one_matcher(&p, os, mt, &ov.span())],
                DeValue::Array(a) => {
                    let mut list = Vec::new();
                    for item in a.iter() {
                        match table_of(item) {
                            Some(mt) => list.push(self.parse_one_matcher(&p, os, mt, &item.span())),
                            None => self.type_err(&p, "a matcher table or an array of them", item),
                        }
                    }
                    list
                }
                _ => {
                    self.type_err(&p, "a matcher table or an array of them", ov);
                    continue;
                }
            };
            out.set(os, Some(list));
        }
        out
    }

    fn parse_mode(&mut self, path: &str, v: &V<'_>) -> Option<ContextMode> {
        match self.enum_val(path, v, &["active", "raw", "off"])? {
            "raw" => Some(ContextMode::Raw),
            "off" => Some(ContextMode::Off),
            _ => Some(ContextMode::Active),
        }
    }

    fn parse_groups(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("group", v) else { return };
        for (idk, gv) in t.iter() {
            let id = idk.get_ref().to_string();
            let path = format!("group.{id}");
            let Some(gt) = self.table_or_err(&path, gv) else { continue };
            let mut g = GroupPart { id: id.clone(), origin: self.origin(&idk.span()), ..Default::default() };
            for (k, v) in gt.iter() {
                let key = k.get_ref().as_ref();
                let p2 = format!("{path}.{key}");
                match key {
                    "title" => g.title = str_of(v).map(str::to_string),
                    "priority" => match int_of(v) {
                        Some(n) => g.priority = Some(n),
                        None => self.type_err(&p2, "an integer", v),
                    },
                    "mode" => g.mode = self.parse_mode(&p2, v),
                    "traits" => {
                        if let Some(list) = self.str_list(&p2, v) {
                            for tr in &list {
                                if tr != "terminal" && tr != "literal_ctrl" {
                                    self.d(
                                        "SH2002",
                                        Severity::Warning,
                                        format!("unknown group trait `{tr}`"),
                                        &v.span(),
                                    );
                                }
                            }
                            g.traits = Some(list);
                        }
                    }
                    "add" => g.add = self.str_list(&p2, v).unwrap_or_default(),
                    "exclude" => g.exclude = self.str_list(&p2, v).unwrap_or_default(),
                    "match" => g.matchers = self.parse_matcher(&p2, v),
                    "unbound" => {
                        if let Some(ut) = self.table_or_err(&p2, v) {
                            g.unbound = self.parse_unbound(&p2, ut);
                        }
                    }
                    "bind" => {
                        if let Some(bt) = self.table_or_err(&p2, v) {
                            self.parse_bind_table(Scope::Group(id.clone()), bt, m);
                        }
                    }
                    _ => self.unknown(
                        &format!("[{path}]"),
                        k,
                        &[
                            "title", "priority", "mode", "traits", "add", "exclude", "match", "unbound",
                            "bind",
                        ],
                    ),
                }
            }
            m.groups.push(g);
        }
    }

    fn parse_apps(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("app", v) else { return };
        for (idk, av) in t.iter() {
            let id = idk.get_ref().to_string();
            let path = format!("app.{id}");
            let Some(at) = self.table_or_err(&path, av) else { continue };
            let mut a = AppPart { id: id.clone(), origin: self.origin(&idk.span()), ..Default::default() };
            for (k, v) in at.iter() {
                let key = k.get_ref().as_ref();
                let p2 = format!("{path}.{key}");
                match key {
                    "name" => a.name = str_of(v).map(str::to_string),
                    "enabled" => a.enabled = self.bool_val(&p2, v),
                    "groups" => a.groups = self.str_list(&p2, v).unwrap_or_default(),
                    "mode" => a.mode = self.parse_mode(&p2, v),
                    "match" => a.matchers = self.parse_matcher(&p2, v),
                    "unbound" => {
                        if let Some(ut) = self.table_or_err(&p2, v) {
                            a.unbound = self.parse_unbound(&p2, ut);
                        }
                    }
                    "bind" => {
                        if let Some(bt) = self.table_or_err(&p2, v) {
                            self.parse_bind_table(Scope::App(id.clone()), bt, m);
                        }
                    }
                    "launch" | "shell_family" | "quit_strategy" | "group_with_parent" | "office_build" => {}
                    _ => self.unknown(
                        &format!("[{path}]"),
                        k,
                        &[
                            "name",
                            "enabled",
                            "groups",
                            "mode",
                            "match",
                            "unbound",
                            "bind",
                            "launch",
                            "shell_family",
                        ],
                    ),
                }
            }
            m.apps.push(a);
        }
    }

    // ---- actions ------------------------------------------------------------------------------

    fn parse_actions(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("action", v) else { return };
        for (idk, av) in t.iter() {
            let id = idk.get_ref().to_string();
            let path = format!("action.\"{id}\"");
            let Some(at) = self.table_or_err(&path, av) else { continue };
            let mut a = ActionPart {
                id: id.clone(),
                origin: self.origin(&idk.span()),
                layer: self.kind.layer(),
                ..Default::default()
            };
            for (k, v) in at.iter() {
                let key = k.get_ref().as_ref();
                let p2 = format!("{path}.{key}");
                match key {
                    "title" => a.title = str_of(v).map(str::to_string),
                    "category" => a.category = str_of(v).map(str::to_string),
                    "kind" => match self.enum_val(&p2, v, &["oneshot", "repeat", "modal"]) {
                        Some("repeat") => a.kind_repeat = Some(true),
                        Some("modal") => {
                            a.kind_modal = Some(true);
                            a.kind_repeat = Some(false);
                        }
                        Some(_) => a.kind_repeat = Some(false),
                        None => {}
                    },
                    "fire_on" => {
                        a.fire_on = match self.enum_val(&p2, v, &["press", "release_all"]) {
                            Some("release_all") => Some(FireOn::ReleaseAll),
                            Some(_) => Some(FireOn::Press),
                            None => None,
                        }
                    }
                    "applies_in" => {
                        a.applies_gui = self.enum_val(&p2, v, &["all", "gui"]).map(|s| s == "gui")
                    }
                    "with_shift" | "args" | "source" => {}
                    "impl" => {
                        let Some(it) = self.table_or_err(&p2, v) else { continue };
                        a.imp = self.parse_impls(&p2, it);
                    }
                    "scoped" => {
                        let Some(arr) = array_of(v) else {
                            self.type_err(&p2, "an array of tables", v);
                            continue;
                        };
                        for sv in arr {
                            let Some(st) = self.table_or_err(&p2, sv) else { continue };
                            let Some(places) = get(st, "scope") else {
                                self.d("SH2001", Severity::Error, "a scoped impl needs `scope`", &sv.span());
                                continue;
                            };
                            let places = self.str_list(&format!("{p2}.scope"), places).unwrap_or_default();
                            let imp = match get(st, "impl").and_then(table_of) {
                                Some(it) => self.parse_impls(&format!("{p2}.impl"), it),
                                None => PerOs::default(),
                            };
                            for s in places {
                                let Some(scope) = parse_scope(&s) else {
                                    self.d(
                                        "SH2001",
                                        Severity::Error,
                                        format!("scope \"{s}\" must be `group:<id>` or `app:<id>`"),
                                        &sv.span(),
                                    );
                                    continue;
                                };
                                a.scoped.push(ScopedImpl {
                                    scope,
                                    imp: imp.clone(),
                                    origin: self.origin(&sv.span()),
                                    layer: self.kind.layer(),
                                });
                            }
                        }
                    }
                    "app" | "aliases" | "terminal_safe" => {
                        if self.kind != FileKind::Builtin && !id.starts_with("user.") && !id.contains(':') {
                            self.d(
                                "SH3013",
                                Severity::Warning,
                                format!("`{key}` of a catalog action is fixed; ignored"),
                                &k.span(),
                            );
                            continue;
                        }
                        match key {
                            "app" => a.app = str_of(v).map(str::to_string),
                            "aliases" => a.aliases = self.str_list(&p2, v).unwrap_or_default(),
                            _ => a.terminal_safe = bool_of(v).unwrap_or(false),
                        }
                    }
                    _ => self.unknown(
                        &format!("[{path}]"),
                        k,
                        &[
                            "title",
                            "category",
                            "kind",
                            "fire_on",
                            "applies_in",
                            "with_shift",
                            "impl",
                            "scoped",
                            "app",
                            "aliases",
                            "source",
                            "terminal_safe",
                        ],
                    ),
                }
            }
            m.actions.push(a);
        }
    }

    /// `impl`: how an action runs on each system.
    fn parse_impls(&mut self, path: &str, t: &DeTable<'_>) -> PerOs<ImplDef> {
        let mut out = PerOs::default();
        for (osk, v) in t.iter() {
            if let Some(os) = self.os_name(path, osk) {
                out.set(os, self.parse_impl(&format!("{path}.{}", os.name()), v, os));
            }
        }
        out
    }

    fn parse_impl(&mut self, path: &str, v: &V<'_>, os: Os) -> Option<ImplDef> {
        let t = self.table_or_err(path, v)?;
        let origin = self.origin(&v.span());
        let mut form: Option<ImplForm> = None;
        let mut fidelity = None;
        let mut builtin: Option<String> = None;
        let mut command = None;
        let mut op = None;
        let mut reverse = false;
        let mut forms = 0;
        for (k, iv) in t.iter() {
            let key = k.get_ref().as_ref();
            match key {
                "chord" => {
                    forms += 1;
                    let s = str_of(iv)?.to_string();
                    let c = self.out_chord("impl chord", &s, os, &iv.span())?;
                    if c.os != os {
                        self.d(
                            "SH3012",
                            Severity::Error,
                            format!("a chord inside {path} must be native to {}", os.name()),
                            &iv.span(),
                        );
                        return None;
                    }
                    let with_fn = s.split('+').any(|t| t.trim().eq_ignore_ascii_case("fn"));
                    form = Some(match c.key.kvk() {
                        _ if with_fn => ImplForm::HostOnly("fn"),
                        None if os == Os::Macos => ImplForm::HostOnly("media key"),
                        _ => ImplForm::Chord(c),
                    });
                }
                "seq" => {
                    forms += 1;
                    form = Some(ImplForm::Seq(self.seq_steps(path, iv, os)?));
                }
                "builtin" => {
                    forms += 1;
                    builtin = str_of(iv).map(str::to_string);
                }
                "args" => {
                    if let Some(at) = table_of(iv) {
                        command = get(at, "command").and_then(str_of).map(str::to_string);
                        op = get(at, "op").and_then(str_of).map(str::to_string);
                        reverse = get(at, "reverse").and_then(bool_of).unwrap_or(false);
                    }
                }
                "session" => {
                    forms += 1;
                    form = str_of(iv).map(|s| ImplForm::Session(s.to_string()));
                }
                "unsupported" => {
                    forms += 1;
                    form = str_of(iv).map(|s| ImplForm::Unsupported(s.to_string()));
                }
                "symbolic_hotkey" => {
                    forms += 1;
                    form = Some(ImplForm::HotKey(int_of(iv).unwrap_or(-1)));
                }
                "os_setting" => {
                    forms += 1;
                    form = Some(ImplForm::HostOnly("os_setting"));
                }
                "launch" | "uri" => {
                    forms += 1;
                    form = Some(ImplForm::Later);
                }
                "fidelity" => {
                    fidelity = self
                        .enum_val(path, iv, &Fidelity::ALL.map(Fidelity::name))
                        .and_then(Fidelity::from_name)
                }
                "min_os" | "context_dependent" | "verified" | "hint" => {}
                "send" => {
                    self.dfix(
                        "SH2002",
                        Severity::Warning,
                        "`send` inside an impl",
                        &k.span(),
                        "write `chord` in impl tables",
                    );
                }
                _ => self.unknown(
                    path,
                    k,
                    &[
                        "chord",
                        "seq",
                        "builtin",
                        "args",
                        "session",
                        "unsupported",
                        "fidelity",
                        "min_os",
                        "verified",
                    ],
                ),
            }
        }
        if let Some(b) = builtin {
            form = Some(ImplForm::Builtin { name: b, command, op, reverse });
        }
        if forms != 1 {
            self.d(
                "SH3012",
                Severity::Error,
                format!("{path} needs exactly one implementation form"),
                &v.span(),
            );
            return None;
        }
        form.map(|form| ImplDef { form, fidelity, origin, layer: self.kind.layer() })
    }

    // ---- sessions -----------------------------------------------------------------------------

    fn parse_sessions(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("session", v) else { return };
        for (nk, sv) in t.iter() {
            let name = nk.get_ref().to_string();
            let path = format!("session.{name}");
            let Some(st) = self.table_or_err(&path, sv) else { continue };
            let mut s =
                SessionPart { name: name.clone(), origin: self.origin(&nk.span()), ..Default::default() };
            // `os` first: it governs the chords below.
            if let Some(ov) = get(st, "os") {
                s.os = self
                    .enum_val(&format!("{path}.os"), ov, &["windows", "macos", "linux"])
                    .and_then(Os::parse);
            }
            let os = s.os.unwrap_or(Os::Windows);
            for (k, v) in st.iter() {
                let key = k.get_ref().as_ref();
                let p2 = format!("{path}.{key}");
                match key {
                    "os" => {}
                    "hold" => match str_of(v).and_then(parse_mods_out) {
                        Some((_, mods)) if !mods.is_empty() => s.hold = Some(mods),
                        _ => self.d(
                            "SH2001",
                            Severity::Error,
                            format!("`{p2}` must be a modifier set such as \"alt\" or \"win+ctrl\""),
                            &v.span(),
                        ),
                    },
                    "start" => {
                        if let Some(c) = str_of(v) {
                            let c = c.to_string();
                            s.start = self.out_chord("session start", &c, os, &v.span());
                        }
                    }
                    "release_owner" => s.release_owner = self.bool_val(&p2, v),
                    "mask_bare_shift" => s.mask_bare_shift = self.bool_val(&p2, v),
                    "max_duration_ms" => s.max_duration_ms = self.u32_val(&p2, v),
                    "other_key" => {
                        let _ = self.enum_val(&p2, v, &["end_then_dispatch"]);
                    }
                    "keys" => {
                        let Some(kt) = self.table_or_err(&p2, v) else { continue };
                        for (kk, kv) in kt.iter() {
                            let kname = kk.get_ref().to_string();
                            let Some(key) = self.key_name(&p2, &kname, &kk.span()) else { continue };
                            let Some(effect) = str_of(kv) else {
                                self.type_err(&format!("{p2}.{kname}"), "a key effect", kv);
                                continue;
                            };
                            let effect = effect.to_string();
                            let def = if effect == "end" {
                                Some(SessionKeyDef::End)
                            } else if effect == "pass" {
                                Some(SessionKeyDef::Pass)
                            } else if effect == "remove" {
                                Some(SessionKeyDef::Remove)
                            } else if effect == "swallow" {
                                Some(SessionKeyDef::Swallow)
                            } else if let Some(c) = effect.strip_prefix("tap_end:") {
                                self.out_chord("session key", c, os, &kv.span()).map(SessionKeyDef::TapEnd)
                            } else if let Some(c) = effect.strip_prefix("tap_once:") {
                                self.out_chord("session key", c, os, &kv.span()).map(SessionKeyDef::TapOnce)
                            } else if let Some(c) = effect.strip_prefix("tap:") {
                                self.out_chord("session key", c, os, &kv.span()).map(SessionKeyDef::Tap)
                            } else {
                                self.d(
                                    "SH2001",
                                    Severity::Error,
                                    format!("session key effect \"{effect}\" must be tap:<chord>, tap_once:<chord>, tap_end:<chord>, end, pass, swallow or remove"),
                                    &kv.span(),
                                );
                                None
                            };
                            if let Some(d) = def {
                                s.keys.push((key, d));
                            }
                        }
                    }
                    _ => self.unknown(
                        &format!("[{path}]"),
                        k,
                        &[
                            "os",
                            "hold",
                            "start",
                            "release_owner",
                            "mask_bare_shift",
                            "max_duration_ms",
                            "other_key",
                            "keys",
                        ],
                    ),
                }
            }
            m.sessions.push(s);
        }
    }

    // ---- host facts (built-in) ----------------------------------------------------------------

    fn parse_host(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(t) = self.table_or_err("host", v) else { return };
        if let Some(u) = get(t, "unassigned_vks").and_then(array_of) {
            m.unassigned_vks = Some(u.iter().filter_map(int_of).map(|n| n as u8).collect());
        }
    }

    fn parse_reserved(&mut self, v: &V<'_>, m: &mut FileModel) {
        let Some(arr) = array_of(v) else { return };
        for rv in arr {
            let Some(t) = table_of(rv) else { continue };
            let id = get(t, "id").and_then(str_of).unwrap_or("").to_string();
            let level = get(t, "level").and_then(str_of).unwrap_or("").to_string();
            let physical = get(t, "physical").and_then(str_of).unwrap_or("").to_string();
            let extra_any = get(t, "extra_mods").and_then(str_of) == Some("any");
            let when_host = get(t, "when_host").and_then(str_of).map(str::to_string);
            let reason = get(t, "reason").and_then(str_of).unwrap_or("").to_string();
            // `*` = any key: parse the modifiers alone.
            let (mods, key) = if let Some(prefix) = physical.strip_suffix("+*") {
                (parse_mods_out(prefix).map(|x| x.1).unwrap_or_default(), None)
            } else {
                match OutChord::parse(&physical, Os::Windows) {
                    Ok((c, _)) => (c.mods, Some(c.key)),
                    Err(_) => continue,
                }
            };
            m.reserved.push(ReservedRow { id, level, mods, key, extra_any, when_host, reason });
        }
    }
}

fn word_value(s: &str) -> BindValue {
    match s {
        "unbind" => BindValue::Unbind,
        "block" => BindValue::Block,
        "passthrough" => BindValue::Passthrough,
        other => BindValue::Action { id: other.to_string() },
    }
}

pub fn parse_scope(s: &str) -> Option<Scope> {
    if let Some(g) = s.strip_prefix("group:") {
        Some(Scope::Group(g.to_string()))
    } else {
        s.strip_prefix("app:").map(|a| Scope::App(a.to_string()))
    }
}

/// Parse a modifier set ("windows:ctrl+shift", "alt", "win+ctrl"); returns (os prefix, mods).
pub fn parse_mods_out(s: &str) -> Option<(Option<Os>, OutMods)> {
    let (os, body) = match s.split_once(':') {
        Some((p, b)) => (Os::parse(p).or(if p == "win" { Some(Os::Windows) } else { None }), b),
        None => (None, s),
    };
    let mut mods = OutMods::NONE;
    for tok in body.split('+') {
        let tok = tok.trim().to_ascii_lowercase();
        let c = match tok.as_str() {
            "ctrl" | "control" => ModClass::Ctrl,
            "shift" => ModClass::Shift,
            "alt" | "opt" | "option" => ModClass::Alt,
            "win" | "cmd" | "super" | "meta" => ModClass::Win,
            _ => return None,
        };
        mods = mods.with(c, None);
    }
    Some((os, mods))
}

/// Minimal semver requirement check: comma-separated `>=`, `>`, `<=`, `<`, `=`, `^`, `~` or bare.
pub fn requirement_met(req: &str, version: &str) -> bool {
    fn parse(v: &str) -> Option<(u64, u64, u64)> {
        let mut it = v.trim().split('.').map(|p| p.trim().parse::<u64>());
        let a = it.next()?.ok()?;
        let b = it.next().map(|r| r.ok()).unwrap_or(Some(0))?;
        let c = it.next().map(|r| r.ok()).unwrap_or(Some(0))?;
        Some((a, b, c))
    }
    let Some(have) = parse(version) else { return false };
    req.split(',').all(|clause| {
        let c = clause.trim();
        let (op, rest) = if let Some(r) = c.strip_prefix(">=") {
            (">=", r)
        } else if let Some(r) = c.strip_prefix("<=") {
            ("<=", r)
        } else if let Some(r) = c.strip_prefix('>') {
            (">", r)
        } else if let Some(r) = c.strip_prefix('<') {
            ("<", r)
        } else if let Some(r) = c.strip_prefix('=') {
            ("=", r)
        } else if let Some(r) = c.strip_prefix('^') {
            ("^", r)
        } else if let Some(r) = c.strip_prefix('~') {
            ("~", r)
        } else {
            ("^", c)
        };
        let Some(want) = parse(rest) else { return false };
        match op {
            ">=" => have >= want,
            "<=" => have <= want,
            ">" => have > want,
            "<" => have < want,
            "=" => have == want,
            "~" => have >= want && have.0 == want.0 && have.1 == want.1,
            _ => {
                // caret
                have >= want
                    && if want.0 > 0 {
                        have.0 == want.0
                    } else if want.1 > 0 {
                        have.0 == 0 && have.1 == want.1
                    } else {
                        have.0 == 0 && have.1 == 0 && have.2 == want.2
                    }
            }
        }
    })
}

/// A Windows key by the name `roles.win` gives it. Alt is the key that Mac shortcuts call Option.
fn win_role(s: &str) -> Option<RoleSide> {
    match s {
        "lalt" => Some(RoleSide::new(Role::Opt, Side::Left)),
        "ralt" => Some(RoleSide::new(Role::Opt, Side::Right)),
        "lctrl" | "rctrl" | "lwin" | "rwin" | "lshift" | "rshift" => RoleSide::parse(s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requirements() {
        assert!(requirement_met(">=0.1", "0.1.0"));
        assert!(!requirement_met(">=0.4", "0.1.0"));
        assert!(requirement_met("^0.1", "0.1.5"));
        assert!(!requirement_met("^0.1", "0.2.0"));
        assert!(requirement_met(">=0.1, <1", "0.9.0"));
    }

    #[test]
    fn mods_out() {
        let (os, m) = parse_mods_out("windows:ctrl+shift").unwrap();
        assert_eq!(os, Some(Os::Windows));
        assert!(m.has(ModClass::Ctrl) && m.has(ModClass::Shift));
        assert!(parse_mods_out("ctrl+k").is_none());
    }
}
