//! Compile stage 11: desired roles, the generated below-hook map (config-spec §3.6.3), live roles
//! against the active map (§3.6.4), the premap, impossible scans and the engine gate.

use crate::scancode::{MapEntry, ScancodeMap};
use samehands_core::config::{BelowHookFacts, Gate, KeyboardProfile, RIGHT_CTRL_SPARE};
use samehands_core::key::{KEY_COUNT, Key, KeySet};
use samehands_core::mods::{ModClass, mod_of_key};
use samehands_core::role::{Role, RolePolicy, RoleSide, Side};
use samehands_core::{Convention, Os};

/// Merged keyboard settings for the selected keyboard id.
#[derive(Clone, Debug)]
pub struct KeyboardSettings {
    pub id: String,
    /// The computer it is connected to.
    pub host: Os,
    /// Whose shortcuts the keys are for. With Windows' own the map puts the keys where they belong and
    /// that is all: no key plays a part in the engine.
    pub habits: Convention,
    /// Configured roles (roles table, before `windows_key` and remaps).
    pub roles: Vec<Option<RoleSide>>,
    /// For Mac shortcuts on another computer.
    pub windows_keys: Vec<Key>,
    pub below_hook_off: bool,
    pub option_native: bool,
    /// The file says `ControlRight = "none"`: a plain Ctrl key, not the ⌘ that shares its scan.
    pub right_ctrl_plain: bool,
    pub tap_timeout_ms: u32,
    pub cmd_scan_left: bool,
    /// Source -> target (None = disabled).
    pub remap: Vec<(Key, Option<Key>)>,
    pub invisible: Vec<Key>,
}

impl KeyboardSettings {
    pub fn new(id: &str) -> KeyboardSettings {
        KeyboardSettings {
            id: id.to_string(),
            host: Os::Windows,
            habits: Convention::Mac,
            roles: vec![None; KEY_COUNT],
            windows_keys: vec![Key::MetaRight],
            below_hook_off: false,
            option_native: false,
            right_ctrl_plain: false,
            tap_timeout_ms: 500,
            cmd_scan_left: false,
            remap: Vec::new(),
            invisible: vec![Key::Fn],
        }
    }
    pub fn cmd_scan_key(&self) -> Key {
        if self.cmd_scan_left { Key::ControlLeft } else { Key::ControlRight }
    }
    /// Whether the engine translates the shortcuts. The computer's own need no help.
    pub fn translates(&self) -> bool {
        self.habits != self.host.shortcuts()
    }
    /// The key that `role` is to the computer.
    fn key_of(&self, role: RoleSide) -> Option<Key> {
        // Both ⌘ keys are one Ctrl key, apart from those of ⌃.
        if role.role() == Role::Cmd && self.host != Os::Macos {
            return Some(self.cmd_scan_key());
        }
        modifier(role.role(), self.host, self.habits).map(|c| c.key(role.side()))
    }
}

/// What a role is to the apps on `host`, for hands used to `habits`. Shortcuts keep their fingers: the key
/// that copies has to arrive as the one that copies there.
pub fn modifier(role: Role, host: Os, habits: Convention) -> Option<ModClass> {
    let mac = host == Os::Macos;
    Some(match role {
        Role::Cmd if mac => ModClass::Win,
        Role::Cmd => ModClass::Ctrl,
        Role::Ctrl if mac && habits == Convention::Win => ModClass::Win,
        Role::Ctrl => ModClass::Ctrl,
        Role::Win if mac && habits == Convention::Win => ModClass::Ctrl,
        Role::Win => ModClass::Win,
        Role::Opt => ModClass::Alt,
        Role::Shift => ModClass::Shift,
        Role::Fn => return None,
    })
}

/// The role a modifier key has when nothing else is said.
fn natural_role(k: Key) -> Option<RoleSide> {
    let (class, side) = mod_of_key(k)?;
    let role = match class {
        ModClass::Ctrl => Role::Ctrl,
        ModClass::Shift => Role::Shift,
        ModClass::Alt => Role::Opt,
        ModClass::Win => Role::Win,
    };
    Some(RoleSide::new(role, side))
}

/// Where a key's desired role came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Realization {
    /// No entry: the key produces itself.
    Itself,
    /// An entry to this scan.
    Scan(u16),
    /// `00 00`.
    Disabled,
}

#[derive(Clone, Debug)]
pub struct KeyboardOutcome {
    pub desired_map: ScancodeMap,
    pub desired_role: Vec<Option<RoleSide>>,
    pub live_role: Vec<Option<RoleSide>>,
    /// Keys whose live role differs from the desired one until the Restart (SH6011).
    pub waiting: Vec<Key>,
    /// Pairs of physical keys that produce the same scan under the desired map (SH6004).
    pub merged: Vec<(Key, Key)>,
    /// SH9006 reasons: the desired map must not be applied.
    pub refusals: Vec<String>,
    pub profile: KeyboardProfile,
    pub below_hook: BelowHookFacts,
}

fn side_of(k: Key) -> Side {
    if k.code().ends_with("Right") { Side::Right } else { Side::Left }
}

/// The role implied by what a key produces under a map (config-spec §3.6.4 table).
fn applied_role(
    physical: Key,
    produced: Option<Key>,
    via_entry: bool,
    s: &KeyboardSettings,
) -> Option<RoleSide> {
    let p = produced?;
    let side = side_of(physical);
    if via_entry && p == s.cmd_scan_key() {
        return Some(RoleSide::new(Role::Cmd, side));
    }
    match p {
        Key::MetaLeft | Key::MetaRight => Some(RoleSide::new(Role::Win, side_of(p))),
        Key::AltLeft | Key::AltRight => Some(RoleSide::new(Role::Opt, side_of(p))),
        Key::ControlLeft | Key::ControlRight => Some(RoleSide::new(Role::Ctrl, side_of(p))),
        Key::ShiftLeft | Key::ShiftRight => Some(RoleSide::new(Role::Shift, side_of(p))),
        Key::Fn => Some(RoleSide::new(Role::Fn, Side::Left)),
        _ => s.roles.get(p.index()).copied().flatten().filter(|_| via_entry),
    }
}

/// Run stage 11. `active` = the map Windows loaded at boot (None = no map). Other systems have no such
/// map: there the program puts the keys in their places, and nothing has to wait.
pub fn compile_keyboard(s: &KeyboardSettings, active: Option<&ScancodeMap>) -> KeyboardOutcome {
    let outcome = compile_against(s, active);
    if s.host == Os::Windows { outcome } else { compile_against(s, Some(&outcome.desired_map)) }
}

fn compile_against(s: &KeyboardSettings, active: Option<&ScancodeMap>) -> KeyboardOutcome {
    let translate = s.translates();
    let below_hook_off = s.below_hook_off && s.host == Os::Windows;
    // 1. Desired roles: roles table, then Windows keys, then remaps (the source takes the target's role).
    let mut desired: Vec<Option<RoleSide>> = s.roles.clone();
    if translate && s.habits == Convention::Win {
        // The keys without a row are what they say, and take part in shortcuts all the same.
        for k in Key::all() {
            desired[k.index()] = desired[k.index()].or(natural_role(k));
        }
    }
    let mut is_win = vec![false; KEY_COUNT];
    for &wk in s.windows_keys.iter().filter(|_| translate && s.habits == Convention::Mac) {
        is_win[wk.index()] = true;
        desired[wk.index()] = Some(RoleSide::new(Role::Win, side_of(wk)));
    }
    let base_roles = desired.clone();
    let base_win = is_win.clone();
    for &(src, tgt) in &s.remap {
        match tgt {
            None => {
                desired[src.index()] = None;
                is_win[src.index()] = false;
            }
            Some(t) => {
                desired[src.index()] = base_roles[t.index()];
                is_win[src.index()] = base_win[t.index()];
            }
        }
    }

    // 2. Realization of each key's role (rules 2-5), then remap sources copy their target's (rule 1).
    let mut real = vec![Realization::Itself; KEY_COUNT];
    let realize = |k: Key, role: Option<RoleSide>, win: bool| -> Realization {
        if win {
            // Of the two Windows keys only the left one opens the overview of every GNOME.
            return if matches!(k, Key::MetaLeft | Key::MetaRight) && s.host != Os::Linux {
                Realization::Itself
            } else {
                Realization::Scan(Key::MetaLeft.map_scan())
            };
        }
        match role.and_then(|r| s.key_of(r)) {
            Some(target) if target != k => Realization::Scan(target.map_scan()),
            _ => Realization::Itself,
        }
    };
    for k in Key::all() {
        if k.map_scan() == 0 {
            continue;
        }
        real[k.index()] = realize(k, base_roles[k.index()], base_win[k.index()]);
    }
    // Cmd keys arrive as Right Ctrl. A right Ctrl that is to stay itself needs a scan of its own.
    let taken = Realization::Scan(Key::ControlRight.map_scan());
    let rc = Key::ControlRight.index();
    if real[rc] == Realization::Itself && real.contains(&taken) {
        // On Windows it is one more Cmd key unless the user says otherwise; elsewhere nobody has to ask.
        let elsewhere = s.host != Os::Windows;
        let to = match base_roles[rc] {
            None if s.right_ctrl_plain || elsewhere => Some(RIGHT_CTRL_SPARE),
            Some(_) if elsewhere => Some(Key::ControlLeft),
            _ => None,
        };
        real[rc] = to.map_or(Realization::Itself, |k| Realization::Scan(k.map_scan()));
    }
    let base_real = real.clone();
    for &(src, tgt) in &s.remap {
        real[src.index()] = match tgt {
            None => Realization::Disabled,
            Some(t) => match base_real[t.index()] {
                Realization::Itself => Realization::Scan(t.map_scan()),
                other => other,
            },
        };
    }

    // 3. Entries in the order the docs print them (Cmd keys, Windows keys, other roles, remaps),
    //    then by source scan. Maps are compared as unordered sets.
    let mut desired_map = ScancodeMap::default();
    let mut groups: [Vec<MapEntry>; 4] = Default::default();
    for k in Key::all() {
        let from = k.map_scan();
        if from == 0 || below_hook_off {
            continue;
        }
        let to = match real[k.index()] {
            Realization::Itself => continue,
            Realization::Scan(t) if t == from => continue,
            Realization::Scan(t) => t,
            Realization::Disabled => 0,
        };
        let rule = if s.remap.iter().any(|(src, _)| *src == k) {
            3
        } else if desired[k.index()].is_some_and(|r| r.role() == Role::Cmd) {
            0
        } else if is_win[k.index()] {
            1
        } else {
            2
        };
        groups[rule].push(MapEntry { from, to });
    }
    for mut g in groups {
        g.sort_by_key(|e| e.from);
        desired_map.entries.extend(g);
    }

    // 4. Merged keys (SH6004) and refusals (SH9006).
    let produces_desired = |k: Key| desired_map.produces(k);
    let mut merged = Vec::new();
    let keys: Vec<Key> = Key::all().filter(|k| k.map_scan() != 0).collect();
    // Only keys the profile knows about can collide (an Apple keyboard has no Right Ctrl, so
    // Left Cmd -> E0 1D does not merge with anything).
    let relevant = |k: Key| {
        desired[k.index()].is_some() || s.remap.iter().any(|(src, tgt)| *src == k || *tgt == Some(k))
    };
    for (i, a) in keys.iter().enumerate() {
        for b in &keys[i + 1..] {
            let (pa, pb) = (produces_desired(*a), produces_desired(*b));
            if pa.is_some() && pa == pb && (pa != Some(*a) || pb != Some(*b)) && relevant(*a) && relevant(*b)
            {
                merged.push((*a, *b));
            }
        }
    }
    let mut refusals = Vec::new();
    let shift_produced =
        keys.iter().any(|k| matches!(produces_desired(*k), Some(Key::ShiftLeft) | Some(Key::ShiftRight)));
    if !shift_produced {
        refusals.push("no key would produce Shift".to_string());
    }
    for k in &keys {
        if s.host != Os::Macos
            && desired[k.index()].is_some_and(|r| r.role() == Role::Cmd)
            && matches!(produces_desired(*k), Some(Key::MetaLeft) | Some(Key::MetaRight))
        {
            refusals.push(format!("{} has the Cmd role but would produce the Windows key", k.code()));
        }
    }

    // 5. Live roles against the active map.
    let empty = ScancodeMap::default();
    let act = active.unwrap_or(&empty);
    let mut live = vec![None; KEY_COUNT];
    let mut waiting = Vec::new();
    for k in Key::all() {
        let i = k.index();
        if k.map_scan() == 0 {
            live[i] = desired[i];
            continue;
        }
        let now = act.produces(k);
        let want = desired_map.produces(k);
        if now == want {
            live[i] = desired[i];
        } else {
            let via_entry = act.entries.iter().any(|e| e.from == k.map_scan());
            live[i] = applied_role(k, now, via_entry, s);
            if live[i] != desired[i] || k == Key::ControlRight {
                waiting.push(k);
            }
        }
    }

    // 6. Premap (OS key -> physical key) and impossible scans from the active map.
    let mut premap = [0u8; KEY_COUNT];
    let mut os_of = [0u8; KEY_COUNT];
    for (i, p) in premap.iter_mut().enumerate() {
        *p = i as u8;
    }
    for (i, o) in os_of.iter_mut().enumerate() {
        *o = i as u8;
    }
    let mut targets = KeySet::EMPTY;
    let mut disabled = KeySet::EMPTY;
    for e in &act.entries {
        if let (0, Some(src)) = (e.to, Key::from_map_scan(e.from)) {
            disabled.insert(src);
        }
        let (Some(src), Some(dst)) = (Key::from_map_scan(e.from), Key::from_map_scan(e.to)) else { continue };
        os_of[src.index()] = dst.0;
        targets.insert(dst);
        // A key that plays no part is what it was made into. One that joins another key in its part is
        // that key.
        let role = |k: Key| live[k.index()].map(|r| r.role());
        let stays = !act.entries.iter().any(|e| e.from == dst.map_scan());
        let spare = src == Key::ControlRight && dst == RIGHT_CTRL_SPARE;
        if spare || (role(src).is_some() && !(stays && role(src) == role(dst))) {
            premap[dst.index()] = src.0;
        }
    }
    let mut impossible = KeySet::EMPTY;
    for e in &act.entries {
        if let Some(src) = Key::from_map_scan(e.from)
            && !targets.contains(src)
        {
            impossible.insert(src);
        }
    }

    // 7. Gate: some key has the Cmd role, but no key realizes it now.
    let any_cmd = desired.iter().any(|r| r.is_some_and(|r| r.role() == Role::Cmd));
    let live_cmd = live.iter().any(|r| r.is_some_and(|r| r.role() == Role::Cmd));
    let gate = if below_hook_off && any_cmd {
        Gate::BelowHookOff
    } else if any_cmd && !live_cmd {
        Gate::RestartRequired
    } else {
        Gate::Open
    };

    // 8. Profile.
    let mut role_of = [RoleSide::NONE; KEY_COUNT];
    for k in Key::all().filter(|_| translate) {
        if let Some(r) = live[k.index()] {
            role_of[k.index()] = r.0;
        }
    }
    let mut policy = [RolePolicy::Native; 6];
    if !s.option_native {
        policy[Role::Opt as usize] = RolePolicy::Lazy;
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |b: u8| {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    };
    for b in role_of.iter().chain(premap.iter()).chain(os_of.iter()) {
        feed(*b);
    }
    for p in policy {
        feed(p as u8);
    }
    for b in s.tap_timeout_ms.to_le_bytes() {
        feed(b);
    }
    let profile =
        KeyboardProfile { id: s.id.clone(), role_of, policy, tap_timeout_ms: s.tap_timeout_ms, hash: h };
    KeyboardOutcome {
        desired_map,
        desired_role: desired,
        live_role: live,
        waiting,
        merged,
        refusals,
        profile,
        below_hook: BelowHookFacts { premap, os_of, impossible, disabled, gate },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apple() -> KeyboardSettings {
        let mut s = KeyboardSettings::new("apple");
        let r = |role, side| Some(RoleSide::new(role, side));
        s.roles[Key::MetaLeft.index()] = r(Role::Cmd, Side::Left);
        s.roles[Key::MetaRight.index()] = r(Role::Cmd, Side::Right);
        s.roles[Key::AltLeft.index()] = r(Role::Opt, Side::Left);
        s.roles[Key::AltRight.index()] = r(Role::Opt, Side::Right);
        s.roles[Key::ControlLeft.index()] = r(Role::Ctrl, Side::Left);
        s.roles[Key::ShiftLeft.index()] = r(Role::Shift, Side::Left);
        s.roles[Key::ShiftRight.index()] = r(Role::Shift, Side::Right);
        s.roles[Key::Fn.index()] = r(Role::Fn, Side::Left);
        s
    }

    #[test]
    fn default_map_bytes() {
        let s = apple();
        let out = compile_keyboard(&s, None);
        assert_eq!(out.desired_map.to_hex(), "00000000 00000000 02000000 1DE05BE0 00000000");
        // Before the Restart: Left Cmd still produces LWin -> Win role; the gate is closed.
        assert_eq!(out.live_role[Key::MetaLeft.index()].map(|r| r.role()), Some(Role::Win));
        assert_eq!(out.below_hook.gate, Gate::RestartRequired);
        assert_eq!(out.waiting, vec![Key::MetaLeft]);
        // After the Restart.
        let out2 = compile_keyboard(&s, Some(&out.desired_map));
        assert_eq!(out2.below_hook.gate, Gate::Open);
        assert_eq!(out2.live_role[Key::MetaLeft.index()].map(|r| r.role()), Some(Role::Cmd));
        assert_eq!(out2.live_role[Key::MetaRight.index()].map(|r| r.role()), Some(Role::Win));
        assert_eq!(out2.below_hook.physical(Key::ControlRight), Key::MetaLeft);
        assert!(out2.below_hook.impossible.contains(Key::MetaLeft));
        assert!(out2.waiting.is_empty());
    }

    #[test]
    fn windows_key_variants() {
        let mut s = apple();
        s.windows_keys = vec![];
        assert_eq!(
            compile_keyboard(&s, None).desired_map.to_hex(),
            "00000000 00000000 03000000 1DE05BE0 1DE05CE0 00000000"
        );
        s.windows_keys = vec![Key::AltRight];
        assert_eq!(
            compile_keyboard(&s, None).desired_map.to_hex(),
            "00000000 00000000 04000000 1DE05BE0 1DE05CE0 5BE038E0 00000000"
        );
        s.windows_keys = vec![Key::MetaRight, Key::CapsLock];
        assert_eq!(
            compile_keyboard(&s, None).desired_map.to_hex(),
            "00000000 00000000 03000000 1DE05BE0 5BE03A00 00000000"
        );
    }

    #[test]
    fn a_plain_right_ctrl_moves_out_of_the_way_of_left_cmd() {
        let mut s = apple();
        let before = compile_keyboard(&s, None).desired_map;
        s.right_ctrl_plain = true;
        let out = compile_keyboard(&s, Some(&before));
        assert_eq!(out.desired_map.to_hex(), "00000000 00000000 03000000 1DE05BE0 76001DE0 00000000");
        assert!(out.merged.is_empty());
        assert_eq!(out.waiting, [Key::ControlRight]);
        assert!(!out.below_hook.right_ctrl_moved());
        let after = compile_keyboard(&s, Some(&out.desired_map));
        assert!(after.waiting.is_empty());
        assert!(after.below_hook.right_ctrl_moved());
        assert_eq!(after.live_role[Key::ControlRight.index()], None);
        assert_eq!(after.live_role[Key::MetaLeft.index()].map(|r| r.role()), Some(Role::Cmd));
        // Back again: the moved key works on until the Restart, and the settings say it waits.
        s.right_ctrl_plain = false;
        let back = compile_keyboard(&s, Some(&out.desired_map));
        assert!(back.below_hook.right_ctrl_moved());
        assert_eq!(back.waiting, [Key::ControlRight]);
        // It is the Windows key, or something else altogether: no spare scan.
        s.right_ctrl_plain = true;
        s.windows_keys = vec![Key::ControlRight];
        assert!(!compile_keyboard(&s, None).desired_map.to_hex().contains("76001DE0"));
    }

    #[test]
    fn capslock_role_and_swap() {
        let mut s = apple();
        s.roles[Key::CapsLock.index()] = Some(RoleSide::new(Role::Ctrl, Side::Left));
        assert_eq!(
            compile_keyboard(&s, None).desired_map.to_hex(),
            "00000000 00000000 03000000 1DE05BE0 1D003A00 00000000"
        );
        let mut s = apple();
        s.remap = vec![(Key::CapsLock, Some(Key::Escape)), (Key::Escape, Some(Key::CapsLock))];
        assert_eq!(
            compile_keyboard(&s, None).desired_map.to_hex(),
            "00000000 00000000 04000000 1DE05BE0 3A000100 01003A00 00000000"
        );
    }

    #[test]
    fn cmd_scan_left() {
        let mut s = apple();
        s.cmd_scan_left = true;
        s.roles[Key::ControlLeft.index()] = Some(RoleSide::new(Role::Ctrl, Side::Right));
        let m = compile_keyboard(&s, None).desired_map;
        assert!(m.entries.contains(&MapEntry { from: 0xE05B, to: 0x001D }));
        assert!(m.entries.contains(&MapEntry { from: 0x001D, to: 0xE01D }));
    }

    #[test]
    fn windows_key_none_before_restart_keeps_win() {
        let mut s = apple();
        let active = compile_keyboard(&s, None).desired_map; // the default map is active
        s.windows_keys = vec![];
        let out = compile_keyboard(&s, Some(&active));
        assert_eq!(out.live_role[Key::MetaRight.index()].map(|r| r.role()), Some(Role::Win));
        assert!(out.waiting.contains(&Key::MetaRight));
        assert_eq!(out.below_hook.gate, Gate::Open);
    }
}
