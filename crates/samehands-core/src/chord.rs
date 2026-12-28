//! Chord notation (config-spec §4): logical triggers (`mac:shift+cmd+k`, `tap:ropt`) and native
//! output chords (`windows:ctrl+shift+tab`).

use crate::key::{Key, KeyClass};
use crate::mods::{ModClass, OutMods, mod_of_key};
use crate::role::{Role, RoleSet, RoleSide, Side, SideReq};
use core::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Os {
    Windows,
    Macos,
    Linux,
}

impl Os {
    pub const ALL: [Os; 3] = [Os::Windows, Os::Macos, Os::Linux];
    /// The system this program was built for.
    pub const HERE: Os = if cfg!(target_os = "windows") {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::Macos
    } else {
        Os::Linux
    };

    pub fn parse(s: &str) -> Option<Os> {
        match s {
            "windows" => Some(Os::Windows),
            "macos" => Some(Os::Macos),
            "linux" => Some(Os::Linux),
            _ => None,
        }
    }
    pub const fn name(self) -> &'static str {
        match self {
            Os::Windows => "windows",
            Os::Macos => "macos",
            Os::Linux => "linux",
        }
    }
    /// As people write it.
    pub const fn title(self) -> &'static str {
        match self {
            Os::Windows => "Windows",
            Os::Macos => "Mac",
            Os::Linux => "Linux",
        }
    }
    /// The shortcuts it has without Same Hands.
    pub const fn shortcuts(self) -> Convention {
        match self {
            Os::Macos => Convention::Mac,
            // Linux desktops follow Windows closely enough.
            Os::Windows | Os::Linux => Convention::Win,
        }
    }
    /// The system whose shortcuts are the same as this one's, but for those with the Windows key.
    pub const fn twin(self) -> Option<Os> {
        match self {
            Os::Windows => Some(Os::Linux),
            Os::Linux => Some(Os::Windows),
            Os::Macos => None,
        }
    }
}

/// Trigger notation.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Convention {
    Mac,
    Win,
}

impl Convention {
    pub const fn other(self) -> Convention {
        match self {
            Convention::Mac => Convention::Win,
            Convention::Win => Convention::Mac,
        }
    }
}

/// What a trigger fires on: a key with modifiers held, or a lone tap of a role key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum TriggerKey {
    Key(Key),
    Tap { role: Role, side: Option<Side> },
}

/// A logical trigger: roles held + one key (or a lone tap), tagged with its convention.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Trigger {
    pub convention: Convention,
    pub roles: RoleSet,
    pub sides: SideReq,
    pub key: TriggerKey,
}

/// A native chord of one OS.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct OutChord {
    pub os: Os,
    pub mods: OutMods,
    pub key: Key,
}

/// Structured parse errors; the config crate maps them to SH3001/SH3006/SH3007/SH3012.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ChordError {
    Empty,
    UnknownKey(String),
    UnknownModifier(String),
    DuplicateModifier(String),
    /// `super`/`meta` in a mac trigger.
    AmbiguousMeta(String),
    /// No non-modifier key (or more than one).
    NeedsOneKey,
    /// A modifier key code used as the chord's key (`cmd+shiftleft`).
    ModifierAsKey(String),
    UnknownPrefix(String),
    /// A sided `win` in the mac convention.
    SidedWin,
}

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChordError::Empty => f.write_str("empty chord"),
            ChordError::UnknownKey(k) => write!(f, "unknown key name `{k}`"),
            ChordError::UnknownModifier(m) => write!(f, "unknown modifier `{m}`"),
            ChordError::DuplicateModifier(m) => write!(f, "modifier `{m}` appears twice"),
            ChordError::AmbiguousMeta(m) => {
                write!(f, "`{m}` is ambiguous in mac notation: did you mean `cmd` or `win`?")
            }
            ChordError::NeedsOneKey => {
                f.write_str("a chord needs exactly one non-modifier key, written last")
            }
            ChordError::ModifierAsKey(k) => {
                write!(f, "`{k}` is a modifier key; use `tap:<modifier>` for a lone modifier tap")
            }
            ChordError::UnknownPrefix(p) => write!(f, "unknown prefix `{p}:`"),
            ChordError::SidedWin => f.write_str("the Windows-key role `win` has no side in mac notation"),
        }
    }
}

/// Non-fatal remarks produced while parsing (mapped to SH3006 / SH3007 by the config crate).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ChordNotes {
    /// A bare `delete` in a mac trigger (forward delete; did you mean `backspace`?).
    pub mac_delete: bool,
    /// `mac:`/`win:` used as an output OS prefix.
    pub os_alias_prefix: bool,
}

fn split_prefix(s: &str) -> (Option<&str>, &str) {
    // A prefix is letters followed by ':' before any '+'.
    if let Some(pos) = s.find(':') {
        let (p, rest) = s.split_at(pos);
        if !p.is_empty() && p.chars().all(|c| c.is_ascii_alphabetic()) && !p.contains('+') {
            return (Some(p), &rest[1..]);
        }
    }
    (None, s)
}

fn tokens(s: &str) -> Result<Vec<String>, ChordError> {
    let s = s.trim();
    if s.is_empty() {
        return Err(ChordError::Empty);
    }
    // Apple glyphs may be written without separators: "⇧⌘K" = "⇧+⌘+K".
    let mut expanded = String::with_capacity(s.len() + 4);
    let chars: Vec<char> = s.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        expanded.push(*c);
        if matches!(c, '⌘' | '⌥' | '⌃' | '⇧') && chars.get(i + 1).is_some_and(|n| *n != '+') {
            expanded.push('+');
        }
    }
    let parts: Vec<String> = expanded.split('+').map(|t| t.trim().to_string()).collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err(ChordError::NeedsOneKey);
    }
    Ok(parts)
}

/// Parse a mac-convention modifier token into a role (+ side).
fn parse_trigger_mod(tok: &str, conv: Convention) -> Result<Option<(Role, Option<Side>)>, ChordError> {
    let lower = tok.to_ascii_lowercase();
    let glyph = match tok {
        "⌘" => Some(Role::Cmd),
        "⌥" => Some(Role::Opt),
        "⌃" => Some(Role::Ctrl),
        "⇧" => Some(Role::Shift),
        _ => None,
    };
    if let Some(r) = glyph {
        return Ok(Some((r, None)));
    }
    let (side, base) = if let Some(rest) = lower.strip_prefix('l').filter(|r| is_mod_base(r)) {
        (Some(Side::Left), rest.to_string())
    } else if let Some(rest) = lower.strip_prefix('r').filter(|r| is_mod_base(r)) {
        (Some(Side::Right), rest.to_string())
    } else {
        (None, lower.clone())
    };
    let role = match (conv, base.as_str()) {
        (_, "cmd") | (_, "command") => Role::Cmd,
        (_, "opt") | (_, "option") | (_, "alt") => Role::Opt,
        (_, "ctrl") | (_, "control") => Role::Ctrl,
        (_, "shift") => Role::Shift,
        (_, "fn") => Role::Fn,
        (Convention::Mac, "win") => {
            if side.is_some() {
                return Err(ChordError::SidedWin);
            }
            Role::Win
        }
        (Convention::Mac, "super") | (Convention::Mac, "meta") => {
            return Err(ChordError::AmbiguousMeta(tok.to_string()));
        }
        (Convention::Win, "win") | (Convention::Win, "super") | (Convention::Win, "meta") => Role::Win,
        _ => return Ok(None),
    };
    Ok(Some((role, side)))
}

/// Several modifiers and no key, written like the front of a trigger: "shift+cmd". Neither key of a
/// pair can be singled out.
pub fn parse_roles(s: &str) -> Option<RoleSet> {
    let mut roles = RoleSet::EMPTY;
    for t in s.split('+') {
        match parse_trigger_mod(t.trim(), Convention::Mac) {
            Ok(Some((role, None))) if !roles.contains(role) => roles = roles.with(role),
            _ => return None,
        }
    }
    (roles.iter().count() > 1).then_some(roles)
}

fn is_mod_base(s: &str) -> bool {
    matches!(
        s,
        "cmd"
            | "command"
            | "opt"
            | "option"
            | "alt"
            | "ctrl"
            | "control"
            | "shift"
            | "fn"
            | "win"
            | "super"
            | "meta"
    )
}

fn parse_key(tok: &str) -> Result<Key, ChordError> {
    match Key::from_name(tok) {
        Some(k) if k.class() == KeyClass::Modifier => Err(ChordError::ModifierAsKey(tok.to_string())),
        Some(k) => Ok(k),
        None => Err(ChordError::UnknownKey(tok.to_string())),
    }
}

impl Trigger {
    /// Parse a trigger string. `default_conv` is the file's `profile.convention`.
    pub fn parse(s: &str, default_conv: Convention) -> Result<(Trigger, ChordNotes), ChordError> {
        let mut notes = ChordNotes::default();
        let (prefix, body) = split_prefix(s.trim());
        let conv = match prefix.map(|p| p.to_ascii_lowercase()) {
            None => default_conv,
            Some(p) if p == "mac" => Convention::Mac,
            Some(p) if p == "win" => Convention::Win,
            Some(p) if p == "tap" => {
                return Self::parse_tap(body, default_conv);
            }
            Some(p) => return Err(ChordError::UnknownPrefix(p)),
        };
        // "mac:tap:opt"
        let (p2, body2) = split_prefix(body);
        if let Some(p2) = p2 {
            if p2.eq_ignore_ascii_case("tap") {
                return Self::parse_tap(body2, conv);
            }
            return Err(ChordError::UnknownPrefix(p2.to_string()));
        }
        let toks = tokens(body)?;
        let (key_tok, mod_toks) = toks.split_last().ok_or(ChordError::Empty)?;
        let mut roles = RoleSet::EMPTY;
        let mut sides = SideReq::ANY;
        for t in mod_toks {
            match parse_trigger_mod(t, conv)? {
                Some((role, side)) => {
                    if roles.contains(role) {
                        return Err(ChordError::DuplicateModifier(t.to_string()));
                    }
                    roles = roles.with(role);
                    if let Some(sd) = side {
                        sides.require(role, sd);
                    }
                }
                None => {
                    // A non-modifier token before the last: either two keys or an unknown modifier.
                    if Key::from_name(t).is_some() {
                        return Err(ChordError::NeedsOneKey);
                    }
                    return Err(ChordError::UnknownModifier(t.to_string()));
                }
            }
        }
        // The key token must not itself be a modifier name.
        if parse_trigger_mod(key_tok, conv).ok().flatten().is_some() {
            return Err(ChordError::NeedsOneKey);
        }
        let key = parse_key(key_tok)?;
        if conv == Convention::Mac && key_tok.eq_ignore_ascii_case("delete") {
            notes.mac_delete = true;
        }
        Ok((Trigger { convention: conv, roles, sides, key: TriggerKey::Key(key) }, notes))
    }

    fn parse_tap(body: &str, conv: Convention) -> Result<(Trigger, ChordNotes), ChordError> {
        let tok = body.trim();
        match parse_trigger_mod(tok, conv)? {
            Some((role, side)) => {
                let mut sides = SideReq::ANY;
                if let Some(s) = side {
                    sides.require(role, s);
                }
                Ok((
                    Trigger {
                        convention: conv,
                        roles: RoleSet::EMPTY,
                        sides,
                        key: TriggerKey::Tap { role, side },
                    },
                    ChordNotes::default(),
                ))
            }
            None => Err(ChordError::UnknownModifier(tok.to_string())),
        }
    }

    /// Canonical spelling (`fn+ctrl+opt+shift+cmd+key`, `win` first; `tap:ropt`).
    pub fn canonical(&self) -> String {
        match self.key {
            TriggerKey::Tap { role, side } => {
                let name = match side {
                    Some(s) => RoleSide::new(role, s).name().to_string(),
                    None => role.name().to_string(),
                };
                format!("tap:{name}")
            }
            TriggerKey::Key(k) => {
                let mut s = String::new();
                if self.roles.contains(Role::Win) {
                    s.push_str("win+");
                }
                for r in self.roles.canonical() {
                    if r == Role::Win {
                        continue;
                    }
                    match self.sides.side_of(r) {
                        Some(sd) => s.push_str(RoleSide::new(r, sd).name()),
                        None => s.push_str(r.name()),
                    }
                    s.push('+');
                }
                // In a Mac-convention trigger a bare `delete` reads as forward delete but warns
                // (SH3006, "did you mean backspace?"), so print the spelling that never does:
                // explain and the diagnostics hand this text back to be pasted into a config file.
                s.push_str(if k == Key::Delete { "forwarddelete" } else { k.chord_name() });
                s
            }
        }
    }

    /// Apple glyph form (`⇧⌘K`), for human output.
    pub fn pretty(&self) -> String {
        match self.key {
            TriggerKey::Tap { .. } => self.canonical(),
            TriggerKey::Key(k) => {
                let mut s = String::new();
                if self.roles.contains(Role::Win) {
                    s.push_str("Win+");
                }
                for r in self.roles.canonical() {
                    if r != Role::Win {
                        s.push_str(r.glyph());
                    }
                }
                let name = k.chord_name();
                if name.len() == 1 {
                    s.push_str(&name.to_ascii_uppercase());
                } else {
                    s.push_str(name);
                }
                s
            }
        }
    }
}

fn parse_out_mod(tok: &str, os: Os) -> Option<(ModClass, Option<Side>)> {
    let lower = tok.to_ascii_lowercase();
    let (side, base) = if let Some(rest) = lower.strip_prefix('l').filter(|r| is_mod_base(r)) {
        (Some(Side::Left), rest.to_string())
    } else if let Some(rest) = lower.strip_prefix('r').filter(|r| is_mod_base(r)) {
        (Some(Side::Right), rest.to_string())
    } else {
        (None, lower)
    };
    let class = match (os, base.as_str()) {
        (_, "ctrl") | (_, "control") => ModClass::Ctrl,
        (_, "shift") => ModClass::Shift,
        (_, "alt") | (_, "opt") | (_, "option") => ModClass::Alt,
        (Os::Macos, "cmd") | (Os::Macos, "command") | (Os::Macos, "⌘") => ModClass::Win,
        (Os::Macos, "⌥") => ModClass::Alt,
        (Os::Macos, "⌃") => ModClass::Ctrl,
        (Os::Macos, "⇧") => ModClass::Shift,
        (Os::Windows, "win") | (Os::Windows, "super") | (Os::Windows, "meta") => ModClass::Win,
        (Os::Linux, "win") | (Os::Linux, "super") | (Os::Linux, "meta") => ModClass::Win,
        _ => return None,
    };
    Some((class, side))
}

impl OutChord {
    /// Parse an output chord. `default_os` applies when there is no prefix.
    pub fn parse(s: &str, default_os: Os) -> Result<(OutChord, ChordNotes), ChordError> {
        let mut notes = ChordNotes::default();
        let (prefix, body) = split_prefix(s.trim());
        let os = match prefix.map(|p| p.to_ascii_lowercase()) {
            None => default_os,
            Some(p) => match p.as_str() {
                "tap" => return Ok((OutChord::parse_tap(body, default_os)?, notes)),
                "windows" => Os::Windows,
                "macos" => Os::Macos,
                "linux" => Os::Linux,
                "win" => {
                    notes.os_alias_prefix = true;
                    Os::Windows
                }
                "mac" => {
                    notes.os_alias_prefix = true;
                    Os::Macos
                }
                _ => return Err(ChordError::UnknownPrefix(p)),
            },
        };
        if let (Some(p), tapped) = split_prefix(body.trim())
            && p.eq_ignore_ascii_case("tap")
        {
            return Ok((OutChord::parse_tap(tapped, os)?, notes));
        }
        let toks = tokens(body)?;
        let (key_tok, mod_toks) = toks.split_last().ok_or(ChordError::Empty)?;
        let mut mods = OutMods::NONE;
        for t in mod_toks {
            if os == Os::Macos && t.eq_ignore_ascii_case("fn") {
                continue; // the Globe/Fn modifier: valid on macOS, never executed on Windows
            }
            match parse_out_mod(t, os) {
                Some((c, side)) => {
                    if mods.has(c) {
                        return Err(ChordError::DuplicateModifier(t.to_string()));
                    }
                    mods = mods.with(c, side);
                }
                None => {
                    if Key::from_name(t).is_some() {
                        return Err(ChordError::NeedsOneKey);
                    }
                    return Err(ChordError::UnknownModifier(t.to_string()));
                }
            }
        }
        if parse_out_mod(key_tok, os).is_some() {
            return Err(ChordError::NeedsOneKey);
        }
        let key = parse_key(key_tok)?;
        Ok((OutChord { os, mods, key }, notes))
    }

    /// `tap:super`: a modifier key alone, down and up again.
    fn parse_tap(body: &str, os: Os) -> Result<OutChord, ChordError> {
        match tokens(body)?.as_slice() {
            [one] => {
                let (class, side) =
                    parse_out_mod(one, os).ok_or_else(|| ChordError::UnknownModifier(one.clone()))?;
                Ok(OutChord { os, mods: OutMods::NONE, key: class.key(side.unwrap_or(Side::Left)) })
            }
            _ => Err(ChordError::NeedsOneKey),
        }
    }

    /// The same chord on `host`, if it means the same there ([`OutMods::on`]).
    pub fn on(self, host: Os) -> Option<OutChord> {
        self.mods.and_key(self.key).on(self.os, host).map(|_| OutChord { os: host, ..self })
    }

    pub fn canonical(&self) -> String {
        if let Some((class, side)) = mod_of_key(self.key) {
            let side = if side == Side::Right { "r" } else { "" };
            return format!("tap:{side}{}", class.name_on(self.os));
        }
        format!("{}{}", self.mods.spelled(self.os), self.key.chord_name())
    }

    /// Human form, e.g. `Ctrl+Shift+Tab`.
    pub fn pretty(&self) -> String {
        let mut s = String::new();
        for c in ModClass::order(self.os) {
            if self.mods.has(c) {
                s.push_str(&capitalize(c.name_on(self.os)));
                s.push('+');
            }
        }
        let k = mod_of_key(self.key).map_or(self.key.chord_name(), |(c, _)| c.name_on(self.os));
        s.push_str(&capitalize(k));
        s
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Trigger {
        Trigger::parse(s, Convention::Mac).unwrap().0
    }

    #[test]
    fn parses_profile_triggers() {
        let tr = t("shift+cmd+left");
        assert_eq!(tr.roles, RoleSet::of(Role::Cmd).with(Role::Shift));
        assert_eq!(tr.key, TriggerKey::Key(Key::ArrowLeft));
        assert_eq!(t("cmd+,").key, TriggerKey::Key(Key::Comma));
        assert_eq!(t("shift+cmd+=").key, TriggerKey::Key(Key::Equal));
        assert_eq!(t("shift+cmd+[").key, TriggerKey::Key(Key::BracketLeft));
        assert_eq!(t("opt+forwarddelete").key, TriggerKey::Key(Key::Delete));
        assert_eq!(t("numlock").roles, RoleSet::EMPTY);
        assert_eq!(t("cmd+`").key, TriggerKey::Key(Key::Backquote));
        assert_eq!(t("⇧⌘K").roles, RoleSet::EMPTY.with(Role::Shift).with(Role::Cmd));
    }

    #[test]
    fn parses_taps_and_sides() {
        let tr = t("tap:ropt");
        assert_eq!(tr.key, TriggerKey::Tap { role: Role::Opt, side: Some(Side::Right) });
        let tr = t("lcmd+k");
        assert_eq!(tr.sides.side_of(Role::Cmd), Some(Side::Left));
        assert_eq!(t("mac:tap:win").key, TriggerKey::Tap { role: Role::Win, side: None });
    }

    #[test]
    fn alt_reads_as_opt_in_mac() {
        assert_eq!(t("alt+k").roles, RoleSet::of(Role::Opt));
    }

    #[test]
    fn errors() {
        assert!(matches!(
            Trigger::parse("cmd+cmd+k", Convention::Mac),
            Err(ChordError::DuplicateModifier(_))
        ));
        assert!(matches!(Trigger::parse("super+k", Convention::Mac), Err(ChordError::AmbiguousMeta(_))));
        assert!(matches!(Trigger::parse("cmd+kk", Convention::Mac), Err(ChordError::UnknownKey(_))));
        assert!(matches!(Trigger::parse("cmd+a+b", Convention::Mac), Err(ChordError::NeedsOneKey)));
        assert!(matches!(Trigger::parse("cmd+", Convention::Mac), Err(ChordError::NeedsOneKey)));
        assert!(matches!(Trigger::parse("cmd+shift", Convention::Mac), Err(ChordError::NeedsOneKey)));
        assert!(matches!(Trigger::parse("lwin+k", Convention::Mac), Err(ChordError::SidedWin)));
    }

    #[test]
    fn mac_delete_note() {
        let (_, n) = Trigger::parse("opt+delete", Convention::Mac).unwrap();
        assert!(n.mac_delete);
    }

    #[test]
    fn canonical_round_trip() {
        for s in [
            "cmd+c",
            "shift+cmd+z",
            "ctrl+opt+shift+cmd+k",
            "win+opt+d",
            "tap:ropt",
            "lcmd+k",
            "opt+cmd+left",
            "cmd+forwarddelete",
            "opt+backspace",
        ] {
            let tr = t(s);
            assert_eq!(tr.canonical(), s, "{s}");
            assert_eq!(t(&tr.canonical()), tr);
        }
        assert_eq!(t("cmd+shift+z").canonical(), "shift+cmd+z");
        // The canonical spelling of forward delete parses without the SH3006 note.
        let (tr, notes) = Trigger::parse("cmd+delete", Convention::Mac).unwrap();
        assert!(notes.mac_delete);
        let (_, notes) = Trigger::parse(&tr.canonical(), Convention::Mac).unwrap();
        assert!(!notes.mac_delete);
    }

    #[test]
    fn outputs() {
        let (c, _) = OutChord::parse("windows:ctrl+shift+tab", Os::Macos).unwrap();
        assert_eq!(c.os, Os::Windows);
        assert!(c.mods.has(ModClass::Ctrl) && c.mods.has(ModClass::Shift));
        assert_eq!(c.key, Key::Tab);
        assert_eq!(c.canonical(), "ctrl+shift+tab");
        assert_eq!(c.pretty(), "Ctrl+Shift+Tab");
        let (c, _) = OutChord::parse("win+printscreen", Os::Windows).unwrap();
        assert!(c.mods.has(ModClass::Win));
        let (c, _) = OutChord::parse("sleep", Os::Windows).unwrap();
        assert_eq!(c.key, Key::Sleep);
        let (c, n) = OutChord::parse("mac:cmd+c", Os::Windows).unwrap();
        assert_eq!(c.os, Os::Macos);
        assert!(n.os_alias_prefix);
        assert!(OutChord::parse("windows:cmd+c", Os::Windows).is_err());
        let (c, _) = OutChord::parse("win+.", Os::Windows).unwrap();
        assert_eq!(c.key, Key::Period);
        let (c, _) = OutChord::parse("super+shift+e", Os::Linux).unwrap();
        assert_eq!((c.canonical().as_str(), c.pretty().as_str()), ("super+shift+e", "Super+Shift+E"));
    }

    /// The signs on an Apple keyboard are names for its keys, in what a Mac gets as in what is pressed.
    #[test]
    fn a_macs_own_shortcuts_can_be_written_with_its_signs() {
        let mac = |s: &str| OutChord::parse(s, Os::Macos).map(|(c, _)| c.canonical());
        assert_eq!(mac("⇧⌘3").as_deref(), Ok("shift+cmd+3"));
        assert_eq!(mac("⌃⌥left").as_deref(), Ok("ctrl+opt+left"));
        assert_eq!(mac("⌘+q").as_deref(), Ok("cmd+q"));
        for other in ["windows:⌘c", "linux:⌃c"] {
            assert!(OutChord::parse(other, Os::Macos).is_err(), "{other}: there are no such keys");
        }
    }

    /// GNOME opens its overview for the Super key alone, and has no other shortcut for it.
    #[test]
    fn a_modifier_key_tapped_alone_is_a_chord_too() {
        let tap =
            |s: &str| OutChord::parse(s, Os::Linux).map(|(c, _)| (c.mods, c.key, c.canonical(), c.pretty()));
        let none = OutMods::NONE;
        assert_eq!(tap("tap:super"), Ok((none, Key::MetaLeft, "tap:super".into(), "Super".into())));
        assert_eq!(tap("tap:rsuper"), Ok((none, Key::MetaRight, "tap:rsuper".into(), "Super".into())));
        assert_eq!(tap("linux:tap:alt"), Ok((none, Key::AltLeft, "tap:alt".into(), "Alt".into())));
        assert_eq!(tap("macos:tap:cmd").map(|t| t.3), Ok("Cmd".into()));
        assert!(tap("tap:super+a").is_err());
        assert!(tap("tap:a").is_err());
        assert!(tap("super").is_err(), "said in so many words, or it is a slip");
        // The Windows key opens the Start menu, and nothing on a desktop that has none.
        let on = |s: &str, host| OutChord::parse(s, Os::Linux).unwrap().0.on(host);
        assert_eq!(on("tap:super", Os::Windows), None);
        assert_eq!(on("tap:alt", Os::Windows).map(|c| c.key), Some(Key::AltLeft));
    }

    #[test]
    fn a_chord_without_the_windows_key_means_the_same_on_windows_and_linux() {
        let on = |s: &str, host| OutChord::parse(s, Os::Windows).unwrap().0.on(host);
        let t = on("windows:ctrl+shift+t", Os::Linux).unwrap();
        assert_eq!((t.os, t.canonical().as_str()), (Os::Linux, "ctrl+shift+t"));
        assert_eq!(on("linux:alt+f4", Os::Windows).map(|c| c.os), Some(Os::Windows));
        assert_eq!(on("windows:win+e", Os::Linux), None);
        assert_eq!(on("linux:super+e", Os::Windows), None);
        assert_eq!(on("windows:ctrl+c", Os::Macos), None);
        assert_eq!(on("macos:cmd+c", Os::Linux), None);
        // At home every chord means what it says.
        for s in ["windows:win+e", "linux:super+e", "macos:cmd+c"] {
            let c = OutChord::parse(s, Os::Windows).unwrap().0;
            assert_eq!(c.on(c.os), Some(c));
        }
    }
}
