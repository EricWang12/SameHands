//! The compiled keymap (design §4.8): per-context dense tables with precedence already flattened.

use crate::binding::{Binding, Call, Script, SessionSpec};
use crate::key::{KEY_COUNT, Key};
use crate::role::{RoleSet, SideReq, SideSet};
use std::sync::Arc;

/// Index into `CompiledKeymap::bindings`.
pub type BindingIdx = u32;

/// Engine behaviour of a context (design §4.13).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum ContextMode {
    #[default]
    Active,
    /// Every event passes untranslated (remote desktops, VMs).
    Raw,
    /// The engine hard-releases and unhooks while this context is in front (games).
    Off,
}

pub mod ctx_flags {
    /// The context's chain has the `terminal` trait.
    pub const TERMINAL: u16 = 0x0001;
}

/// One side alternative of a cell: the first alternative whose side requirement is met wins.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Alt {
    pub sides: SideReq,
    pub binding: BindingIdx,
    /// Index + 1 of the next alternative (0 = end of chain).
    pub next: u32,
}

/// One flattened context: app -> its groups by priority -> global.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ContextTable {
    pub name: String,
    pub mode: ContextMode,
    pub flags: u16,
    /// Physical key -> row index + 1 (0 = no row for this key).
    pub key_rows: Vec<u16>,
    /// Per row: per unsided held RoleSet -> alternative chain head index + 1 (0 = empty).
    pub rows: Vec<[u32; RoleSet::COUNT]>,
    pub alts: Vec<Alt>,
    /// Per held RoleSet: the binding used when no row matches.
    pub fallback: [BindingIdx; RoleSet::COUNT],
    /// Lone-tap bindings per `role * 2 + side` (index + 1; 0 = none).
    pub taps: [u32; 12],
}

impl ContextTable {
    pub fn new(name: impl Into<String>) -> ContextTable {
        ContextTable {
            name: name.into(),
            mode: ContextMode::Active,
            flags: 0,
            key_rows: vec![0; KEY_COUNT],
            rows: Vec::new(),
            alts: Vec::new(),
            fallback: [0; RoleSet::COUNT],
            taps: [0; 12],
        }
    }

    /// Add a binding for (key, roles, side requirement). Sided alternatives are tried first.
    pub fn insert(&mut self, key: Key, roles: RoleSet, sides: SideReq, binding: BindingIdx) {
        let row = match self.key_rows[key.index()] {
            0 => {
                self.rows.push([0; RoleSet::COUNT]);
                let r = self.rows.len() as u16;
                self.key_rows[key.index()] = r;
                r
            }
            r => r,
        } as usize
            - 1;
        let new_idx = self.alts.len() as u32;
        let head = self.rows[row][roles.index()];
        if sides.is_any() {
            // Append at the end: either-side rows are tried after sided ones.
            self.alts.push(Alt { sides, binding, next: 0 });
            if head == 0 {
                self.rows[row][roles.index()] = new_idx + 1;
            } else {
                let mut cur = head as usize - 1;
                while self.alts[cur].next != 0 {
                    cur = self.alts[cur].next as usize - 1;
                }
                self.alts[cur].next = new_idx + 1;
            }
        } else {
            self.alts.push(Alt { sides, binding, next: head });
            self.rows[row][roles.index()] = new_idx + 1;
        }
    }

    /// O(1) lookup (plus a short side chain). `None` = no row: use the fallback.
    #[inline]
    pub fn lookup(&self, key: Key, roles: RoleSet, held: SideSet) -> Option<BindingIdx> {
        let row = *self.key_rows.get(key.index())?;
        if row == 0 {
            return None;
        }
        let mut cur = self.rows.get(row as usize - 1)?[roles.index()];
        while cur != 0 {
            let alt = self.alts.get(cur as usize - 1)?;
            if alt.sides.satisfied_by(held) {
                return Some(alt.binding);
            }
            cur = alt.next;
        }
        None
    }

    #[inline]
    pub fn tap(&self, role_side: usize) -> Option<BindingIdx> {
        match self.taps.get(role_side).copied().unwrap_or(0) {
            0 => None,
            i => Some(i - 1),
        }
    }
}

/// Every context table plus the shared pools.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct CompiledKeymap {
    /// Context 0 is global.
    pub contexts: Vec<ContextTable>,
    pub bindings: Vec<Binding>,
    pub scripts: Vec<Arc<Script>>,
    pub calls: Vec<Call>,
    pub sessions: Vec<SessionSpec>,
    /// Short notices for `Unsupported`/`notify` (our own wording, never user text).
    pub notices: Vec<Arc<str>>,
}

impl CompiledKeymap {
    /// Intern a binding (identical bindings share an index).
    pub fn intern(&mut self, b: Binding) -> BindingIdx {
        if let Some(i) = self.bindings.iter().position(|x| *x == b) {
            return i as BindingIdx;
        }
        self.bindings.push(b);
        (self.bindings.len() - 1) as BindingIdx
    }

    #[inline]
    pub fn binding(&self, idx: BindingIdx) -> &Binding {
        static EMPTY: Binding = Binding::Empty;
        self.bindings.get(idx as usize).unwrap_or(&EMPTY)
    }

    #[inline]
    pub fn context(&self, id: u16) -> &ContextTable {
        self.contexts.get(id as usize).or_else(|| self.contexts.first()).expect("context 0 always exists")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::role::{Role, RoleSide, Side};

    #[test]
    fn sided_alternatives_are_tried_first() {
        let mut t = ContextTable::new("global");
        let any = SideReq::ANY;
        let mut left = SideReq::ANY;
        left.require(Role::Cmd, Side::Left);
        t.insert(Key::KeyK, RoleSet::of(Role::Cmd), any, 7);
        t.insert(Key::KeyK, RoleSet::of(Role::Cmd), left, 9);
        let mut held = SideSet::default();
        held.insert(RoleSide::new(Role::Cmd, Side::Left));
        assert_eq!(t.lookup(Key::KeyK, RoleSet::of(Role::Cmd), held), Some(9));
        let mut held_r = SideSet::default();
        held_r.insert(RoleSide::new(Role::Cmd, Side::Right));
        assert_eq!(t.lookup(Key::KeyK, RoleSet::of(Role::Cmd), held_r), Some(7));
        assert_eq!(t.lookup(Key::KeyJ, RoleSet::of(Role::Cmd), held_r), None);
        assert_eq!(t.lookup(Key::KeyK, RoleSet::EMPTY, held_r), None);
    }
}
