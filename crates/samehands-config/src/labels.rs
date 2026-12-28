//! Key names as people read them: what is pressed as those who are used to these shortcuts write it (`⇧⌘4`,
//! or `Win+Shift+S`), and what is sent as the people of that system write it (`Super+Shift+S`).

use crate::keyboard::modifier;
use samehands_core::mods::{ModClass, OutMods};
use samehands_core::role::{Role, Side};
use samehands_core::{Convention, Key, Os, OutChord, RoleSet, Trigger, TriggerKey};

/// What an Apple keyboard has printed on the key.
pub fn mac_key(k: Key) -> String {
    match k {
        Key::Enter => "return".into(),
        Key::Backspace => "delete".into(),
        Key::Delete => "fwd delete".into(),
        Key::Escape => "esc".into(),
        Key::NumLock => "clear".into(),
        Key::CapsLock => "caps lock".into(),
        Key::ControlLeft => "Left ⌃".into(),
        Key::ControlRight => "Right ⌃".into(),
        Key::AltLeft => "Left ⌥".into(),
        Key::AltRight => "Right ⌥".into(),
        Key::MetaLeft => "Left ⌘".into(),
        Key::MetaRight => "Right ⌘".into(),
        Key::ShiftLeft => "Left ⇧".into(),
        Key::ShiftRight => "Right ⇧".into(),
        _ => common(k),
    }
}

/// The name people use on a keyboard that is no Apple one.
fn pc_key(k: Key, os: Os) -> String {
    match k {
        Key::Escape => "Esc".into(),
        Key::PrintScreen if os == Os::Linux => "Print".into(),
        Key::PrintScreen => "PrtScn".into(),
        Key::PageUp => "Page Up".into(),
        Key::PageDown => "Page Down".into(),
        Key::ArrowLeft => "Left".into(),
        Key::ArrowRight => "Right".into(),
        Key::ArrowUp => "Up".into(),
        Key::ArrowDown => "Down".into(),
        Key::Space => "Space".into(),
        Key::Tab => "Tab".into(),
        Key::MetaLeft | Key::MetaRight => modifier_name(ModClass::Win, os).into(),
        _ => common(k),
    }
}

fn common(k: Key) -> String {
    match k {
        Key::ArrowLeft => "←",
        Key::ArrowRight => "→",
        Key::ArrowUp => "↑",
        Key::ArrowDown => "↓",
        Key::Space => "space",
        Key::Tab => "tab",
        Key::PageUp => "page up",
        Key::PageDown => "page down",
        Key::Home => "Home",
        Key::End => "End",
        Key::AudioVolumeUp => "Volume up",
        Key::AudioVolumeDown => "Volume down",
        Key::AudioVolumeMute => "Mute",
        Key::MediaPlayPause => "Play/Pause",
        Key::MediaTrackNext => "Next track",
        Key::MediaTrackPrevious => "Previous track",
        Key::MediaStop => "Stop",
        _ => {
            let name = k.chord_name();
            return match k.code().strip_prefix("Numpad") {
                Some(rest) => format!("keypad {}", rest.to_lowercase()),
                None if name.chars().count() == 1 || name.starts_with('f') => name.to_uppercase(),
                None => k.code().to_string(),
            };
        }
    }
    .into()
}

/// A modifier as those who are used to these shortcuts call it.
pub fn role_name(r: Role, habits: Convention) -> &'static str {
    match r {
        Role::Ctrl if habits == Convention::Win => "Ctrl",
        Role::Opt if habits == Convention::Win => "Alt",
        Role::Shift if habits == Convention::Win => "Shift",
        _ => r.glyph(),
    }
}

/// The order in which both write them.
pub fn in_order(roles: RoleSet) -> impl Iterator<Item = Role> {
    let win = roles.contains(Role::Win).then_some(Role::Win);
    win.into_iter().chain(roles.canonical().filter(|r| *r != Role::Win))
}

/// One label per key cap: `["⇧", "⌘", "4"]`, `["Win", "Shift", "S"]`.
pub fn caps(t: &Trigger) -> Vec<String> {
    let name = |r: Role, side: Option<Side>| {
        let g = role_name(r, t.convention);
        match side {
            Some(Side::Left) => format!("left {g}"),
            Some(Side::Right) => format!("right {g}"),
            None => g.to_string(),
        }
    };
    match t.key {
        TriggerKey::Tap { role, side } => vec![format!("tap {}", name(role, side))],
        TriggerKey::Key(k) => {
            let key = match t.convention {
                Convention::Mac => mac_key(k),
                Convention::Win => pc_key(k, Os::Windows),
            };
            in_order(t.roles).map(|r| name(r, t.sides.side_of(r))).chain([key]).collect()
        }
    }
}

/// `⇧⌘4`, `⌘ space`, `Win+E`; for Windows shortcuts `Ctrl+Shift+V`.
pub fn user_chord(t: &Trigger) -> String {
    let caps = caps(t);
    if t.convention == Convention::Win {
        return caps.join("+");
    }
    let mut s = String::new();
    for (i, c) in caps.iter().enumerate() {
        let last = i + 1 == caps.len();
        if last && i > 0 && c.chars().count() > 1 && !s.ends_with('+') {
            s.push(' ');
        }
        s.push_str(c);
        if !last && c.ends_with("Win") {
            s.push('+');
        } else if !last && c.contains(' ') {
            s.push(' ');
        }
    }
    s
}

fn modifier_name(m: ModClass, os: Os) -> &'static str {
    match (m, os) {
        (ModClass::Ctrl, Os::Macos) => "⌃",
        (ModClass::Alt, Os::Macos) => "⌥",
        (ModClass::Shift, Os::Macos) => "⇧",
        (ModClass::Win, Os::Macos) => "⌘",
        (ModClass::Ctrl, _) => "Ctrl",
        (ModClass::Alt, _) => "Alt",
        (ModClass::Shift, _) => "Shift",
        (ModClass::Win, Os::Windows) => "Win",
        (ModClass::Win, Os::Linux) => "Super",
    }
}

/// What the computer gets, as its own people write it: `Win+Shift+S`, `Super+Shift+S`, `⇧⌘S`.
pub fn os_chord(c: &OutChord) -> String {
    let names = ModClass::order(c.os).into_iter().filter(|m| c.mods.has(*m)).map(|m| modifier_name(m, c.os));
    if c.os == Os::Macos {
        let key = mac_key(c.key);
        let gap = if key.chars().count() > 1 && !c.mods.is_empty() { " " } else { "" };
        return names.collect::<String>() + gap + &key;
    }
    names.map(|n| format!("{n}+")).collect::<String>() + &pc_key(c.key, c.os)
}

/// Esc with ⌘ or ⌥ and no rule of its own reaches the app as plain Esc.
pub fn esc_alone(t: &Trigger) -> bool {
    t.key == TriggerKey::Key(Key::Escape) && t.roles.escape_goes_alone()
}

/// What an app sees when Same Hands leaves the chord alone: `⌘K` arrives as `Ctrl+K`.
pub fn passes_as(t: &Trigger, os: Os) -> Option<OutChord> {
    let TriggerKey::Key(key) = t.key else { return None };
    Some(OutChord { os, mods: seen_as(t, os), key })
}

/// The modifiers an app on `os` sees for the keys of a trigger.
pub(crate) fn seen_as(t: &Trigger, os: Os) -> OutMods {
    let class = |r| modifier(r, os, t.convention);
    t.roles.iter().filter_map(class).fold(OutMods::NONE, |mods, c| mods.with(c, None))
}
