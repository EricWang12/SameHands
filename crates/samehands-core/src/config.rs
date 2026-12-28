//! The immutable bundle the compiler publishes to the engine (design §3.3).

use crate::chord::Os;
use crate::context::AppResolver;
use crate::key::{KEY_COUNT, Key, KeySet};
use crate::keymap::CompiledKeymap;
use crate::role::{Role, RolePolicy, RoleSide};
use arrayvec::ArrayVec;

/// Whether the engine may run Active given the below-hook map (SH6013).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Gate {
    #[default]
    Open,
    /// Some key has the Cmd role but the active map realizes it for none of them.
    RestartRequired,
    /// `below_hook = "off"`: M1 has no hook-only path, so the engine passes everything.
    BelowHookOff,
}

/// Where the keyboard map moves a right Ctrl key that is to stay Ctrl while Cmd keys use its scan.
/// Apple keyboards end at F19.
pub const RIGHT_CTRL_SPARE: Key = Key::F24;

/// What the keyboard map does, as the normalizer needs it (design §4.5, §4.7). Windows itself applies it,
/// below the hook; on other systems it is up to the program ([`crate::normalize::Places`]).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct BelowHookFacts {
    /// OS-visible key -> physical key (inverse of the active map; identity where unmapped).
    pub premap: [u8; KEY_COUNT],
    /// Physical key -> OS-visible key under the active map.
    pub os_of: [u8; KEY_COUNT],
    /// OS keys hardware cannot produce under the active map (E0 5B under the default map).
    pub impossible: KeySet,
    /// Physical keys that do nothing at all.
    pub disabled: KeySet,
    pub gate: Gate,
}

impl BelowHookFacts {
    pub fn identity() -> BelowHookFacts {
        let mut premap = [0u8; KEY_COUNT];
        for (i, p) in premap.iter_mut().enumerate() {
            *p = i as u8;
        }
        BelowHookFacts {
            premap,
            os_of: premap,
            impossible: KeySet::EMPTY,
            disabled: KeySet::EMPTY,
            gate: Gate::Open,
        }
    }
    #[inline]
    pub fn physical(&self, os_key: Key) -> Key {
        Key(self.premap[os_key.index()])
    }
    #[inline]
    pub fn os_key(&self, physical: Key) -> Key {
        Key(self.os_of[physical.index()])
    }
    /// The right Ctrl key arrives as `RIGHT_CTRL_SPARE`; the engine presses Right Ctrl for it.
    #[inline]
    pub fn right_ctrl_moved(&self) -> bool {
        self.os_key(Key::ControlRight) == RIGHT_CTRL_SPARE
    }
}

/// Live roles and policies of the active keyboard profile on this host.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct KeyboardProfile {
    pub id: String,
    /// Physical key -> `RoleSide` value, or `RoleSide::NONE`.
    pub role_of: [u8; KEY_COUNT],
    pub policy: [RolePolicy; 6],
    pub tap_timeout_ms: u32,
    /// Hash of roles + policies + premap: a change forces a hard release.
    pub hash: u64,
}

impl KeyboardProfile {
    pub fn empty(id: &str) -> KeyboardProfile {
        KeyboardProfile {
            id: id.to_string(),
            role_of: [RoleSide::NONE; KEY_COUNT],
            policy: [RolePolicy::Native; 6],
            tap_timeout_ms: 500,
            hash: 0,
        }
    }
    #[inline]
    pub fn role_of(&self, k: Key) -> Option<RoleSide> {
        match self.role_of[k.index()] {
            RoleSide::NONE => None,
            v => Some(RoleSide(v)),
        }
    }
    #[inline]
    pub fn policy(&self, r: Role) -> RolePolicy {
        self.policy[r as usize]
    }
    /// Keys that currently carry `role`.
    pub fn keys_with(&self, r: Role) -> impl Iterator<Item = Key> + '_ {
        Key::all().filter(move |k| self.role_of(*k).is_some_and(|rs| rs.role() == r))
    }
}

/// `[engine.windows]`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EngineOptions {
    pub mask_vk: u8,
    /// A lone Option tap with no `tap:opt` binding taps Alt (`option_tap = "alt"`).
    pub option_tap_alt: bool,
    pub mask_engine_releases: bool,
    pub mask_bare_modifier_release: bool,
    /// Other tools' injected input passes untranslated (`foreign_injected = "pass"`).
    pub foreign_injected_pass: bool,
    /// Run Active even while PowerToys Keyboard Manager is enabled: `powertoys_kbm = "active"`, or
    /// Windows shortcuts, which leave nothing to translate.
    pub powertoys_kbm_active: bool,
    pub echo_timeout_min_ms: u32,
}

impl Default for EngineOptions {
    fn default() -> Self {
        EngineOptions {
            mask_vk: 0xE8,
            option_tap_alt: false,
            mask_engine_releases: true,
            mask_bare_modifier_release: true,
            foreign_injected_pass: true,
            powertoys_kbm_active: false,
            echo_timeout_min_ms: 50,
        }
    }
}

/// `[safety]`.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SafetyConfig {
    /// Physical keys; the last key triggers.
    pub panic_chords: Vec<ArrayVec<Key, 4>>,
    pub second_press_pause: bool,
    pub window_ms: u32,
}

impl Default for SafetyConfig {
    fn default() -> Self {
        let mut c = ArrayVec::new();
        c.push(Key::ShiftLeft);
        c.push(Key::ShiftRight);
        c.push(Key::Escape);
        SafetyConfig { panic_chords: vec![c], second_press_pause: true, window_ms: 3000 }
    }
}

/// Everything the engine needs, published atomically (one `SetConfig`).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EngineConfig {
    pub generation: u32,
    pub host: Os,
    pub below_hook: BelowHookFacts,
    pub keyboard: KeyboardProfile,
    pub keymap: CompiledKeymap,
    pub resolver: AppResolver,
    pub engine: EngineOptions,
    pub safety: SafetyConfig,
}

impl EngineConfig {
    /// A pass-through configuration (no roles, no bindings): what runs before the first compile.
    pub fn passthrough() -> EngineConfig {
        use crate::binding::Binding;
        use crate::keymap::ContextTable;
        let mut keymap = CompiledKeymap::default();
        let native = keymap.intern(Binding::Native);
        let mut global = ContextTable::new("global");
        global.fallback = [native; 64];
        keymap.contexts.push(global);
        EngineConfig {
            generation: 0,
            host: Os::HERE,
            below_hook: BelowHookFacts::identity(),
            keyboard: KeyboardProfile::empty("none"),
            keymap,
            resolver: AppResolver::default(),
            engine: EngineOptions::default(),
            safety: SafetyConfig::default(),
        }
    }
}
