//! Logical roles (Cmd, Option, Control, Shift, Fn, Win), sides and role sets (design §4.6).

use core::fmt;

/// A logical modifier role. `Win` is the Windows-key role (the key named by `windows_key`).
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Role {
    Cmd = 0,
    Opt = 1,
    Ctrl = 2,
    Shift = 3,
    Fn = 4,
    Win = 5,
}

impl Role {
    pub const ALL: [Role; 6] = [Role::Cmd, Role::Opt, Role::Ctrl, Role::Shift, Role::Fn, Role::Win];

    #[inline]
    pub const fn bit(self) -> u8 {
        1 << (self as u8)
    }
    pub fn from_index(i: u8) -> Option<Role> {
        Role::ALL.get(i as usize).copied()
    }
    /// Mac-convention spelling ("cmd", "opt", ...).
    pub const fn name(self) -> &'static str {
        match self {
            Role::Cmd => "cmd",
            Role::Opt => "opt",
            Role::Ctrl => "ctrl",
            Role::Shift => "shift",
            Role::Fn => "fn",
            Role::Win => "win",
        }
    }
    /// Apple glyph, for human-readable output.
    pub const fn glyph(self) -> &'static str {
        match self {
            Role::Cmd => "⌘",
            Role::Opt => "⌥",
            Role::Ctrl => "⌃",
            Role::Shift => "⇧",
            Role::Fn => "fn",
            Role::Win => "Win",
        }
    }
    /// Canonical mac write order: fn+ctrl+opt+shift+cmd (+ win last).
    pub const fn canonical_rank(self) -> u8 {
        match self {
            Role::Fn => 0,
            Role::Ctrl => 1,
            Role::Opt => 2,
            Role::Shift => 3,
            Role::Cmd => 4,
            Role::Win => 5,
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Side {
    Left = 0,
    Right = 1,
}

/// A role with its side, packed as `role * 2 + side` (12 values).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct RoleSide(pub u8);

impl RoleSide {
    pub const NONE: u8 = 0xFF;
    pub const fn new(role: Role, side: Side) -> RoleSide {
        RoleSide((role as u8) * 2 + side as u8)
    }
    pub fn role(self) -> Role {
        Role::from_index(self.0 / 2).unwrap_or(Role::Fn)
    }
    pub fn side(self) -> Side {
        if self.0 & 1 == 1 { Side::Right } else { Side::Left }
    }
    pub fn index(self) -> usize {
        self.0 as usize
    }
    /// "lcmd", "ropt", ...
    pub fn name(self) -> &'static str {
        const N: [&str; 12] = [
            "lcmd", "rcmd", "lopt", "ropt", "lctrl", "rctrl", "lshift", "rshift", "lfn", "rfn", "lwin",
            "rwin",
        ];
        N.get(self.0 as usize).copied().unwrap_or("?")
    }
    pub fn parse(s: &str) -> Option<RoleSide> {
        let (side, base) = match s.as_bytes().first() {
            Some(b'l') => (Side::Left, &s[1..]),
            Some(b'r') => (Side::Right, &s[1..]),
            _ => return None,
        };
        let role = match base {
            "cmd" => Role::Cmd,
            "opt" => Role::Opt,
            "ctrl" => Role::Ctrl,
            "shift" => Role::Shift,
            "fn" => Role::Fn,
            "win" => Role::Win,
            _ => return None,
        };
        Some(RoleSide::new(role, side))
    }
}

impl fmt::Debug for RoleSide {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A set of roles (6 bits): the dense lookup index of the compiled keymap.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct RoleSet(pub u8);

impl RoleSet {
    pub const EMPTY: RoleSet = RoleSet(0);
    pub const COUNT: usize = 64;
    /// The roles that make a shortcut of another key.
    pub const SHORTCUT: RoleSet = RoleSet::of(Role::Cmd).with(Role::Opt).with(Role::Ctrl);

    #[inline]
    pub const fn of(role: Role) -> RoleSet {
        RoleSet(role.bit())
    }
    #[inline]
    pub const fn contains(self, role: Role) -> bool {
        self.0 & role.bit() != 0
    }
    #[inline]
    pub const fn with(self, role: Role) -> RoleSet {
        RoleSet(self.0 | role.bit())
    }
    #[inline]
    pub const fn without(self, role: Role) -> RoleSet {
        RoleSet(self.0 & !role.bit())
    }
    #[inline]
    /// Whether Esc without a shortcut of its own reaches the app as plain Esc when these are held.
    /// Control and Shift alone keep Windows' own (Start, Task Manager).
    pub const fn escape_goes_alone(self) -> bool {
        self.contains(Role::Cmd) || self.contains(Role::Opt)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
    #[inline]
    pub const fn index(self) -> usize {
        (self.0 & 63) as usize
    }
    #[inline]
    pub const fn union(self, o: RoleSet) -> RoleSet {
        RoleSet(self.0 | o.0)
    }
    #[inline]
    pub const fn intersect(self, o: RoleSet) -> RoleSet {
        RoleSet(self.0 & o.0)
    }
    pub fn iter(self) -> impl Iterator<Item = Role> {
        Role::ALL.into_iter().filter(move |r| self.contains(*r))
    }
    /// Roles in canonical mac order.
    pub fn canonical(self) -> impl Iterator<Item = Role> {
        let mut v: [Role; 6] = Role::ALL;
        v.sort_by_key(|r| r.canonical_rank());
        v.into_iter().filter(move |r| self.contains(*r))
    }
}

impl fmt::Debug for RoleSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        f.write_str("{")?;
        for r in self.canonical() {
            if !first {
                f.write_str("+")?;
            }
            first = false;
            f.write_str(r.name())?;
        }
        f.write_str("}")
    }
}

/// Which sides of each role are held: bit `2*role + side`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default, Debug)]
pub struct SideSet(pub u16);

impl SideSet {
    #[inline]
    pub fn insert(&mut self, rs: RoleSide) {
        self.0 |= 1 << rs.0;
    }
    #[inline]
    pub fn has(self, role: Role, side: Side) -> bool {
        self.0 & (1 << RoleSide::new(role, side).0) != 0
    }
}

/// A side requirement of a trigger (`lcmd+k`): for each role in `mask`, the side given by `right`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Debug)]
pub struct SideReq {
    pub mask: u8,
    pub right: u8,
}

impl SideReq {
    pub const ANY: SideReq = SideReq { mask: 0, right: 0 };

    pub fn require(&mut self, role: Role, side: Side) {
        self.mask |= role.bit();
        if side == Side::Right {
            self.right |= role.bit();
        } else {
            self.right &= !role.bit();
        }
    }
    pub fn is_any(self) -> bool {
        self.mask == 0
    }
    /// Is this requirement satisfied by the held sides?
    pub fn satisfied_by(self, held: SideSet) -> bool {
        for role in Role::ALL {
            if self.mask & role.bit() != 0 {
                let side = if self.right & role.bit() != 0 { Side::Right } else { Side::Left };
                if !held.has(role, side) {
                    return false;
                }
            }
        }
        true
    }
    pub fn side_of(self, role: Role) -> Option<Side> {
        if self.mask & role.bit() == 0 {
            None
        } else if self.right & role.bit() != 0 {
            Some(Side::Right)
        } else {
            Some(Side::Left)
        }
    }
}

/// How a role behaves on the host (derived per host by the compiler; design §4.6).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RolePolicy {
    /// The physical key reaches the OS as its host modifier (Cmd as Right Ctrl, Control, Shift, Win).
    #[default]
    Native,
    /// Swallowed until a chord resolves; materialized as its host modifier on unbound keys (Option).
    Lazy,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roleside_round_trip() {
        for r in Role::ALL {
            for s in [Side::Left, Side::Right] {
                let rs = RoleSide::new(r, s);
                assert_eq!(rs.role(), r);
                assert_eq!(rs.side(), s);
                assert_eq!(RoleSide::parse(rs.name()), Some(rs));
            }
        }
    }

    #[test]
    fn side_req() {
        let mut req = SideReq::ANY;
        req.require(Role::Cmd, Side::Left);
        let mut held = SideSet::default();
        held.insert(RoleSide::new(Role::Cmd, Side::Right));
        assert!(!req.satisfied_by(held));
        held.insert(RoleSide::new(Role::Cmd, Side::Left));
        assert!(req.satisfied_by(held));
    }

    #[test]
    fn roleset_debug_is_canonical() {
        let r = RoleSet::of(Role::Cmd).with(Role::Shift).with(Role::Ctrl);
        assert_eq!(format!("{r:?}"), "{ctrl+shift+cmd}");
    }
}
