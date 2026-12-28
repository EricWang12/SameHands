//! Compile stages 5-13 (config-spec §11.1): merge layers, materialize per host, rank and flatten
//! per context, reachability, lowering, fallbacks, keyboard, guardrails, emit.

use crate::diag::{Diag, Severity};
use crate::impls::{Host, Impls};
use crate::keyboard::{KeyboardOutcome, KeyboardSettings, compile_keyboard};
use crate::labels::seen_as;
use crate::model::*;
use crate::parse::Parser;
use crate::scancode::ScancodeMap;
use samehands_core::binding::{
    Binding, BuiltinArgs, BuiltinError, Call, FireOn, Repeat, Script, ScriptStep, SessionKey, SessionSpec,
    Stroke,
};
use samehands_core::config::{EngineConfig, EngineOptions, SafetyConfig};
use samehands_core::context::{AppResolver, Matcher, ResolverEntry};
use samehands_core::keymap::{BindingIdx, CompiledKeymap, ContextMode, ContextTable, ctx_flags};
use samehands_core::mods::{ModClass, OutMods};
use samehands_core::role::{Role, RoleSet, RoleSide, Side};
use samehands_core::{Convention, Key, KeyClass, Os, OutChord, Trigger, TriggerKey};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// The only host state the compiler reads.
#[derive(Clone, Debug)]
pub struct HostFacts {
    pub os: Os,
    /// The map Windows loaded at boot (None = no map is active). On other systems the program puts the
    /// keys in their places itself, and this does not count.
    pub active_map: Option<ScancodeMap>,
    /// `DisableLockWorkstation` is set in HKCU or HKLM.
    pub lock_disabled: bool,
}

impl HostFacts {
    pub fn on(os: Os) -> HostFacts {
        HostFacts { os, active_map: None, lock_disabled: false }
    }
}

/// A Windows PC without a keyboard map, whatever this program runs on.
impl Default for HostFacts {
    fn default() -> Self {
        HostFacts::on(Os::Windows)
    }
}

/// Facts used for diagnostics only; they never change the compiled output.
#[derive(Clone, Debug, Default)]
pub struct AdvisoryFacts {
    pub input_hotkeys_enabled: bool,
    pub kbm_enabled_with_rows: bool,
    pub virtualbox_host_key_rctrl: Option<bool>,
}

/// Explain data for one trigger in one context.
#[derive(Clone, Debug)]
pub struct ExplainRecord {
    pub context: u16,
    pub trigger: Trigger,
    /// Winner first.
    pub candidates: Vec<CandidateInfo>,
    pub binding: Option<BindingIdx>,
    pub impl_note: String,
    /// Fidelity of the impl that realizes the winning action (config-spec §3.9; through an
    /// `unsupported = "<id>"` fallback, the least faithful of the two). `None` when no impl
    /// realizes an action here: the winner is no action, or the action is unsupported or
    /// gui-only in this context.
    pub fidelity: Option<Fidelity>,
}

#[derive(Clone, Debug)]
pub struct CandidateInfo {
    pub value: String,
    pub scope: String,
    pub layer: u8,
    pub tier: u8,
    pub origin: Origin,
    pub row_id: Option<String>,
}

pub struct CompileOutput {
    pub config: Arc<EngineConfig>,
    /// Whose shortcuts the user is used to. With Windows' own the engine translates nothing.
    pub habits: Convention,
    /// The ids of the keyboards to leave alone. Always empty where the system cannot tell them apart.
    pub left_out: Vec<String>,
    pub diagnostics: Vec<Diag>,
    /// Files rejected at file granularity (the caller substitutes their last-good copy).
    pub rejected: Vec<usize>,
    pub keyboard: KeyboardOutcome,
    pub explain: Vec<ExplainRecord>,
    /// Context names and chains, by context id.
    pub contexts: Vec<ContextInfo>,
    pub file_names: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct ContextInfo {
    pub name: String,
    pub chain: Vec<String>,
    pub mode: ContextMode,
    pub terminal: bool,
}

impl CompileOutput {
    pub fn errors(&self) -> usize {
        self.diagnostics.iter().filter(|d| d.is_error()).count()
    }
    pub fn file_name(&self, o: &Origin) -> &str {
        self.file_names.get(o.file).map(|s| s.as_str()).unwrap_or("?")
    }
}

#[derive(Clone, Debug, Default)]
struct MergedAction {
    id: String,
    title: Option<String>,
    kind_repeat: bool,
    fire_on: FireOn,
    applies_gui: bool,
    impls: Impls,
    aliases: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct MergedGroup {
    id: String,
    priority: i64,
    mode: Option<ContextMode>,
    traits: Vec<String>,
    add: Vec<String>,
    exclude: Vec<String>,
    matchers: Vec<Matcher>,
    unbound: SlotPolicies,
    decl: usize,
}

#[derive(Clone, Debug, Default)]
struct MergedApp {
    id: String,
    off: bool,
    groups: Vec<String>,
    mode: Option<ContextMode>,
    matchers: Vec<Matcher>,
    unbound: SlotPolicies,
}

#[derive(Clone, Debug, Default)]
struct MergedSession {
    name: String,
    os: Option<Os>,
    hold: Option<OutMods>,
    start: Option<OutChord>,
    release_owner: bool,
    mask_bare_shift: bool,
    max_duration_ms: u32,
    keys: Vec<(Key, SessionKeyDef)>,
    origin: Origin,
}

impl MergedSession {
    /// Like a chord: every key it holds or taps has to mean the same there.
    fn works_on(&self, host: Os) -> bool {
        let os = self.os.unwrap_or(Os::Windows);
        let taps = self.keys.iter().filter_map(|(_, d)| match d {
            SessionKeyDef::Tap(c) | SessionKeyDef::TapEnd(c) | SessionKeyDef::TapOnce(c) => Some(c),
            _ => None,
        });
        self.hold.unwrap_or_default().on(os, host).is_some()
            && self.start.iter().chain(taps).all(|c| c.on(host).is_some())
    }
}

#[derive(Clone, Debug)]
struct Ctx {
    name: String,
    app: Option<String>,
    /// Groups by priority (highest first).
    groups: Vec<String>,
    mode: ContextMode,
    terminal: bool,
    matchers: Vec<Matcher>,
    rank: u32,
    unbound: SlotPolicies,
}

#[derive(Clone, Debug)]
struct Candidate {
    entry: usize,
    trigger: Trigger,
    value: BindValue,
    tier: u8,
    layer: u8,
    os_specific: u8,
    ordinal: u32,
}

struct Settings {
    macro_max_steps: u32,
    macro_max_text: u32,
    macro_max_wait_ms: u32,
    macro_max_duration_ms: u32,
}

struct Compiler<'a> {
    files: &'a [SourceFile],
    facts: &'a HostFacts,
    host: Os,
    diags: Vec<Diag>,
    seen_diags: HashSet<(String, u32, u32, &'static str, String)>,
    actions: BTreeMap<String, MergedAction>,
    alias_of: HashMap<String, String>,
    groups: Vec<MergedGroup>,
    apps: Vec<MergedApp>,
    sessions: Vec<MergedSession>,
    session_index: HashMap<String, u16>,
    keymap: CompiledKeymap,
    notice_index: HashMap<String, u16>,
    settings: Settings,
    kb: Option<KeyboardOutcome>,
    kb_settings: KeyboardSettings,
}

pub fn compile(
    files: &[SourceFile],
    facts: &HostFacts,
    advisory: &AdvisoryFacts,
    generation: u32,
    want_explain: bool,
) -> CompileOutput {
    let mut diags = Vec::new();
    let mut ordinal = 0u32;
    let mut models = Vec::new();
    let mut rejected = Vec::new();
    for (i, f) in files.iter().enumerate() {
        let m = Parser::new(i, f, &mut diags, &mut ordinal).parse(&f.text);
        if m.rejected {
            rejected.push(i);
        } else {
            models.push(m);
        }
    }
    let c = Compiler {
        files,
        facts,
        host: facts.os,
        diags,
        seen_diags: HashSet::new(),
        actions: BTreeMap::new(),
        alias_of: HashMap::new(),
        groups: Vec::new(),
        apps: Vec::new(),
        sessions: Vec::new(),
        session_index: HashMap::new(),
        keymap: CompiledKeymap::default(),
        notice_index: HashMap::new(),
        settings: Settings {
            macro_max_steps: 64,
            macro_max_text: 4096,
            macro_max_wait_ms: 1000,
            macro_max_duration_ms: 3000,
        },
        kb: None,
        kb_settings: KeyboardSettings::new("apple"),
    };
    // Layers: builtin < user < machine (stable within a layer).
    models.sort_by_key(|m| m.kind.layer());
    c.run(&models, advisory, generation, want_explain, rejected)
}

impl<'a> Compiler<'a> {
    fn name(&self, file: usize) -> &str {
        self.files.get(file).map(|f| f.name.as_str()).unwrap_or("")
    }

    fn diag_at(&mut self, code: &'static str, sev: Severity, msg: impl Into<String>, o: Origin) {
        let msg = msg.into();
        let file = self.name(o.file).to_string();
        let key = (file.clone(), o.line, o.col, code, msg.clone());
        if self.seen_diags.insert(key) {
            self.diags.push(Diag::new(code, sev, msg).at(&file, (o.line, o.col)));
        }
    }

    fn diag(&mut self, code: &'static str, sev: Severity, msg: impl Into<String>) {
        let msg = msg.into();
        let key = (String::new(), 0, 0, code, msg.clone());
        if self.seen_diags.insert(key) {
            self.diags.push(Diag::new(code, sev, msg));
        }
    }

    fn run(
        mut self,
        models: &[FileModel],
        advisory: &AdvisoryFacts,
        generation: u32,
        want_explain: bool,
        rejected: Vec<usize>,
    ) -> CompileOutput {
        // ---- Stage 5: merge settings-like tables ------------------------------------------------
        let mut engine = EngineOptions::default();
        let mut safety_chords: Option<(Vec<Vec<Key>>, Origin)> = None;
        let mut second_press_pause = true;
        let mut window_ms = 3000;
        let mut allow_no_panic = false;
        let mut keyboard_id = "apple".to_string();
        let mut habits = Convention::Mac;
        let mut disable_tags: Vec<String> = Vec::new();
        let mut global_unbound = SlotPolicies::default();
        let mut mask_engine_origin = None;
        let mut mask_bare_origin = None;
        let mut mask_vk_origin = None;
        let mut unassigned_vks: Vec<u8> = Vec::new();
        let mut reserved: Vec<ReservedRow> = Vec::new();
        for m in models {
            habits = m.profile.shortcuts.unwrap_or(habits);
        }
        for m in models {
            let s = &m.settings;
            if let Some(v) = s.macro_max_steps {
                self.settings.macro_max_steps = v;
            }
            if let Some(v) = s.macro_max_text {
                self.settings.macro_max_text = v;
            }
            if let Some(v) = s.macro_max_wait_ms {
                self.settings.macro_max_wait_ms = v;
            }
            if let Some(v) = s.macro_max_duration_ms {
                self.settings.macro_max_duration_ms = v;
            }
            let sf = &m.safety;
            if let Some(v) = &sf.panic_chords {
                safety_chords = Some(v.clone());
            }
            if let Some(v) = sf.second_press_pause {
                second_press_pause = v;
            }
            if let Some(v) = sf.window_ms {
                window_ms = v;
            }
            if let Some(v) = sf.allow_no_panic_chord {
                allow_no_panic = v;
            }
            if let Some(k) = &m.profile.keyboard {
                keyboard_id = k.clone();
            }
            if let Some(t) = &m.profile.disable_tags {
                disable_tags = t.clone();
            }
            if m.is_for(habits) {
                global_unbound.overlay(&m.profile.unbound);
            }
            if let Some(u) = &m.unassigned_vks {
                unassigned_vks = u.clone();
            }
            reserved.extend(m.reserved.iter().cloned());
        }

        // What is written for this system comes last, so that it counts.
        let systems = self.host.twin().into_iter().chain([self.host]);
        for e in systems.flat_map(|os| models.iter().filter_map(move |m| m.engine.get(os))) {
            if let Some((v, o)) = e.mask_vk {
                engine.mask_vk = v;
                mask_vk_origin = Some(o);
            }
            if let Some(v) = e.option_tap_alt {
                engine.option_tap_alt = v;
            }
            if let Some((v, o)) = e.mask_engine_releases {
                engine.mask_engine_releases = v;
                mask_engine_origin = Some(o);
            }
            if let Some((v, o)) = e.mask_bare_modifier_release {
                engine.mask_bare_modifier_release = v;
                mask_bare_origin = Some(o);
            }
            if let Some(v) = e.foreign_injected_pass {
                engine.foreign_injected_pass = v;
            }
            if let Some(v) = e.powertoys_kbm_active {
                engine.powertoys_kbm_active = v;
            }
            if let Some(v) = e.echo_timeout_min_ms {
                engine.echo_timeout_min_ms = v;
            }
        }

        // The computer's own shortcuts need no translation: the rows wait in their files, no key plays a
        // part in the engine, and nothing gets in its way.
        let mut ks = KeyboardSettings::new(&keyboard_id);
        (ks.host, ks.habits) = (self.host, habits);
        let translate = ks.translates();
        engine.powertoys_kbm_active |= !translate;

        // ---- Keyboard settings ------------------------------------------------------------------
        let mut remap_meta: Vec<(Key, bool, Origin)> = Vec::new();
        let mut kb_found = false;
        for m in models {
            for k in m.keyboards.iter().filter(|k| k.id == keyboard_id) {
                kb_found = true;
                for (key, role, _unsafe, _o) in k.roles(habits) {
                    ks.roles[key.index()] = *role;
                    if *key == Key::ControlRight {
                        ks.right_ctrl_plain = role.is_none();
                    }
                }
                if let Some((wk, _)) = &k.windows_key {
                    ks.windows_keys = wk.clone();
                }
                if let Some(v) = k.below_hook_off {
                    ks.below_hook_off = v;
                }
                if let Some(v) = k.option_native {
                    ks.option_native = v;
                }
                if let Some(v) = k.tap_timeout_ms {
                    ks.tap_timeout_ms = v;
                }
                if let Some(v) = k.cmd_scan_left {
                    ks.cmd_scan_left = v;
                }
                if let Some(v) = k.invisible.get(self.host) {
                    ks.invisible = v.clone();
                }
                for (src, tgt, u, o) in &k.remap {
                    ks.remap.retain(|(s, _)| s != src);
                    remap_meta.retain(|(s, _, _)| s != src);
                    remap_meta.push((*src, *u, *o));
                    match tgt {
                        RemapTarget::To(t) => ks.remap.push((*src, Some(*t))),
                        RemapTarget::Disabled => ks.remap.push((*src, None)),
                        RemapTarget::Clear => {}
                    }
                }
            }
        }
        if !kb_found {
            self.diag(
                "SH3003",
                Severity::Warning,
                format!("keyboard profile `{keyboard_id}` is not defined"),
            );
        }
        // SH9003: a remap that leaves no key producing an essential key's function needs
        // `unsafe_ok = true`; without it the remap is refused (the key keeps working).
        let produced_by_other =
            |ks: &KeyboardSettings, k: Key| ks.remap.iter().any(|(s, t)| *s != k && *t == Some(k));
        let mut refused = Vec::new();
        for (src, _tgt) in ks.remap.clone() {
            let acknowledged = remap_meta.iter().any(|(s, u, _)| *s == src && *u);
            if is_essential(src) && !acknowledged && !produced_by_other(&ks, src) {
                let o = remap_meta.iter().find(|(s, _, _)| *s == src).map(|x| x.2).unwrap_or_default();
                self.diag_at(
                    "SH9003",
                    Severity::Error,
                    format!(
                        "remapping {} leaves no key that produces it; add `unsafe_ok = true` to that entry to do it anyway",
                        src.code()
                    ),
                    o,
                );
                refused.push(src);
            }
        }
        ks.remap.retain(|(s, _)| !refused.contains(s));
        let kbo = compile_keyboard(&ks, self.facts.active_map.as_ref());
        self.kb_settings = ks.clone();

        // ---- Groups, apps, actions, sessions ----------------------------------------------------
        self.merge_catalog(models, habits);
        self.check_builtins(models);

        // ---- Rows -------------------------------------------------------------------------------
        let mut row_verdict: HashMap<String, (u8, bool)> = HashMap::new();
        let known_ids: HashSet<String> =
            models.iter().flat_map(|m| m.bindings.iter().filter_map(|b| b.id.clone())).collect();
        for m in models {
            let layer = m.kind.layer();
            for (id, o) in
                m.rows_enable.iter().map(|x| (x, true)).chain(m.rows_disable.iter().map(|x| (x, false)))
            {
                if !known_ids.contains(&id.0) {
                    self.diag_at(
                        "SH3020",
                        Severity::Warning,
                        format!("[rows] names an unknown row id `{}`", id.0),
                        id.1,
                    );
                }
                let e = row_verdict.entry(id.0.clone()).or_insert((layer, o));
                if layer > e.0 {
                    *e = (layer, o);
                } else if layer == e.0 && !o {
                    e.1 = false; // within a layer, disable wins
                }
            }
        }

        // ---- Contexts ---------------------------------------------------------------------------
        let ctxs = self.build_contexts(&global_unbound);

        // ---- Stage 6 + 8: materialize per host, reachability ------------------------------------
        let all_bindings: Vec<&BindEntry> =
            models.iter().filter(|_| translate).flat_map(|m| m.bindings.iter()).collect();
        let mut cands: Vec<Candidate> = Vec::new();
        for (i, b) in all_bindings.iter().enumerate() {
            if b.disabled {
                continue;
            }
            if b.trigger.convention != habits {
                // The shipped rows for the other shortcuts are no news.
                if !b.builtin {
                    let msg = match habits {
                        Convention::Mac => "written as a Windows shortcut, and yours are Mac shortcuts",
                        Convention::Win => "written as a Mac shortcut, and yours are Windows shortcuts",
                    };
                    self.diag_at("SH5008", Severity::Info, msg, b.origin);
                }
                continue;
            }
            if let Some(only) = &b.only
                && !only.contains(&self.host)
            {
                continue;
            }
            // A row shipped with `enabled = false` can be switched on (or any row off) by [rows].
            let mut enabled = b.enabled;
            if let Some((_, v)) = b.id.as_ref().and_then(|id| row_verdict.get(id)) {
                enabled = *v;
            }
            if !enabled || b.tags.iter().any(|t| disable_tags.contains(t)) {
                continue;
            }
            let mut trigger = b.trigger;
            let mut value = b.value.clone();
            if let Some(on) = b.on.get(self.host) {
                if on.disabled {
                    continue;
                }
                if let Some(t) = on.trigger {
                    trigger = t;
                }
                if let Some(v) = &on.value {
                    value = v.clone();
                }
            }
            if let BindValue::Inert(why) = &value {
                if *why == "menu" || *why == "no default output" {
                    let msg = format!(
                        "this binding's output is for another OS; add `on.{}` to use it here",
                        self.host.name()
                    );
                    self.diag_at("SH5007", Severity::Info, msg, b.origin);
                }
                continue;
            }
            let Some(value) = value.on(self.host) else {
                let here = self.host.title();
                let msg = match &value {
                    BindValue::Send(c) => {
                        format!(
                            "`send = \"{}:...\"` is inactive on {here} until M2 translates it",
                            c.os.name()
                        )
                    }
                    BindValue::Text(_) => format!("Same Hands cannot type text on {here}"),
                    BindValue::Seq(steps) if steps.iter().any(|s| matches!(s, SeqStep::Text(_))) => {
                        format!("this macro types text or has keys of another OS; inactive on {here}")
                    }
                    _ => format!("this macro has chord steps for another OS; inactive on {here} until M2"),
                };
                self.diag_at("SH5007", Severity::Info, msg, b.origin);
                continue;
            };
            if matches!(b.scope, Scope::Global)
                && trigger.roles.is_empty()
                && matches!(value, BindValue::Block)
                && matches!(trigger.key, TriggerKey::Key(k) if is_essential(k))
                && !b.unsafe_ok
            {
                self.diag_at(
                    "SH9003",
                    Severity::Error,
                    format!(
                        "blocking {} everywhere needs `unsafe_ok = true` on the entry",
                        trigger.canonical()
                    ),
                    b.origin,
                );
                continue;
            }
            if !self.reachable(&trigger, &kbo, b.origin) {
                continue;
            }
            let tier = if b.layer >= 3 || (b.builtin && b.protect) { 2 } else { 0 };
            cands.push(Candidate {
                entry: i,
                trigger,
                value,
                tier,
                layer: b.layer,
                os_specific: b.only.as_ref().is_some_and(|o| o.contains(&self.host)) as u8,
                ordinal: b.ordinal,
            });
        }
        // SH4001: two spellings of one chord in the same scope and layer.
        {
            let mut seen: HashMap<(String, u8, Trigger), Origin> = HashMap::new();
            for c in &cands {
                let b = all_bindings[c.entry];
                let key = (b.scope.describe(), b.layer, c.trigger);
                if let Some(prev) = seen.insert(key, b.origin) {
                    let msg = format!(
                        "\"{}\" is bound twice in {} (the later entry wins; first at line {})",
                        c.trigger.canonical(),
                        b.scope.describe(),
                        prev.line
                    );
                    self.diag_at("SH4001", Severity::Warning, msg, b.origin);
                }
            }
        }

        // ---- Stage 7 + 9 + 10: rank, lower, fallbacks per context -------------------------------
        let mut explain = Vec::new();
        self.kb = Some(kbo.clone());
        let mut tables = Vec::new();
        for (ci, ctx) in ctxs.iter().enumerate() {
            let mut table = ContextTable::new(ctx.name.clone());
            table.mode = ctx.mode;
            table.flags = if ctx.terminal { ctx_flags::TERMINAL } else { 0 };
            // candidates in scope
            let mut by_trigger: HashMap<Trigger, Vec<&Candidate>> = HashMap::new();
            for c in &cands {
                let b = all_bindings[c.entry];
                if self.scope_in(&b.scope, ctx) {
                    by_trigger.entry(c.trigger).or_default().push(c);
                }
            }
            let mut triggers: Vec<Trigger> = by_trigger.keys().copied().collect();
            triggers.sort_by_key(|t| t.canonical());
            let mut unsided_taps: Vec<(Role, BindingIdx)> = Vec::new();
            let mut sided_taps: Vec<(RoleSide, BindingIdx)> = Vec::new();
            for t in triggers {
                let mut list = by_trigger.remove(&t).unwrap_or_default();
                list.sort_by(|a, b| {
                    let ka = self.rank_key(a, all_bindings[a.entry], ctx);
                    let kb = self.rank_key(b, all_bindings[b.entry], ctx);
                    kb.cmp(&ka)
                });
                let Some(winner) = list.first().copied() else { continue };
                let wb = all_bindings[winner.entry];
                // SH4005: a user rule overrides a protected built-in row.
                if wb.layer >= 3 && !matches!(wb.scope, Scope::Global) {
                    for l in list.iter().skip(1) {
                        let lb = all_bindings[l.entry];
                        if lb.builtin && lb.protect {
                            let msg = format!(
                                "\"{}\" in {} overrides protected row {}",
                                t.canonical(),
                                wb.scope.describe(),
                                lb.id.clone().unwrap_or_default()
                            );
                            self.diag_at("SH4005", Severity::Warning, msg, wb.origin);
                        }
                    }
                }
                let (binding, note, fidelity) = self.lower(winner, wb, ctx);
                if want_explain {
                    explain.push(ExplainRecord {
                        context: ci as u16,
                        trigger: t,
                        candidates: list
                            .iter()
                            .map(|c| {
                                let b = all_bindings[c.entry];
                                CandidateInfo {
                                    value: describe_value(&c.value),
                                    scope: b.scope.describe(),
                                    layer: b.layer,
                                    tier: c.tier,
                                    origin: b.origin,
                                    row_id: b.id.clone(),
                                }
                            })
                            .collect(),
                        binding,
                        impl_note: note,
                        fidelity,
                    });
                }
                let Some(bidx) = binding else { continue };
                match t.key {
                    TriggerKey::Key(k) => table.insert(k, t.roles, t.sides, bidx),
                    TriggerKey::Tap { role, side: Some(s) } => {
                        sided_taps.push((RoleSide::new(role, s), bidx))
                    }
                    TriggerKey::Tap { role, side: None } => unsided_taps.push((role, bidx)),
                }
            }
            for (role, b) in unsided_taps {
                table.taps[RoleSide::new(role, Side::Left).index()] = b + 1;
                table.taps[RoleSide::new(role, Side::Right).index()] = b + 1;
            }
            for (rs, b) in sided_taps {
                table.taps[rs.index()] = b + 1;
            }
            // Fallbacks (stage 10).
            for r in 0..64u8 {
                table.fallback[r as usize] = self.fallback(RoleSet(r), &ctx.unbound, &kbo);
            }
            tables.push(table);
        }
        self.keymap.contexts = tables;

        // ---- Stage 12: guardrails ---------------------------------------------------------------
        let mut safety = SafetyConfig { panic_chords: Vec::new(), second_press_pause, window_ms };
        let default_chord: Vec<Key> = vec![Key::ShiftLeft, Key::ShiftRight, Key::Escape];
        match safety_chords {
            Some((chords, o)) => {
                if chords.is_empty() {
                    if allow_no_panic {
                        self.diag_at(
                            "SH9008",
                            Severity::Warning,
                            "no panic chord: a stuck keyboard can only be fixed by signing out",
                            o,
                        );
                    } else {
                        self.diag_at(
                            "SH9001",
                            Severity::Error,
                            "`panic_chords` is empty; the default chord stays (set allow_no_panic_chord = true to remove it)",
                            o,
                        );
                        safety.panic_chords.push(default_chord.iter().copied().collect());
                    }
                }
                for ch in chords {
                    match self.check_panic_chord(&ch, &kbo, o) {
                        true => safety.panic_chords.push(ch.iter().copied().collect()),
                        false => {
                            if !safety.panic_chords.iter().any(|c| c.as_slice() == default_chord.as_slice()) {
                                safety.panic_chords.push(default_chord.iter().copied().collect());
                            }
                        }
                    }
                }
            }
            None => safety.panic_chords.push(default_chord.iter().copied().collect()),
        }
        if !engine.mask_engine_releases {
            let o = mask_engine_origin.unwrap_or_default();
            self.diag_at(
                "SH9010",
                Severity::Warning,
                "mask_engine_releases = false: engine-made Alt/Win releases may open the menu bar or Start",
                o,
            );
        }
        if !engine.mask_bare_modifier_release && advisory.input_hotkeys_enabled {
            let o = mask_bare_origin.unwrap_or_default();
            self.diag_at(
                "SH9009",
                Severity::Warning,
                "mask_bare_modifier_release = false while Windows input-language hotkeys are on",
                o,
            );
        }
        if self.host == Os::Windows && !unassigned_vks.is_empty() && !unassigned_vks.contains(&engine.mask_vk)
        {
            let o = mask_vk_origin.unwrap_or_default();
            self.diag_at(
                "SH9011",
                Severity::Warning,
                format!("mask_vk {:#04x} is not in the unassigned-VK allow-list", engine.mask_vk),
                o,
            );
        }
        if ks.windows_keys.is_empty() && translate {
            self.diag(
                "SH9007",
                Severity::Info,
                "windows_key = \"none\": there is no Windows key; consider binding `launcher.open` (Win+S)",
            );
        }
        for (a, b) in &kbo.merged {
            self.diag(
                "SH6004",
                Severity::Warning,
                format!(
                    "{} and {} produce the same key under the generated map: sided triggers merge",
                    a.code(),
                    b.code()
                ),
            );
        }
        if !kbo.waiting.is_empty() && !ks.below_hook_off {
            let names: Vec<&str> = kbo.waiting.iter().map(|k| k.code()).collect();
            let need = match &kbo.desired_map {
                m if m.is_empty() => "no Scancode Map".to_string(),
                m => format!("Scancode Map {}", m.to_hex()),
            };
            self.diag(
                "SH6011",
                Severity::Warning,
                format!(
                    "the keyboard settings need {need}; until `samehands scancode-map apply` and a Restart, {} {} current role",
                    names.join(", "),
                    if names.len() == 1 { "keeps its" } else { "keep their" }
                ),
            );
        }
        match kbo.below_hook.gate {
            samehands_core::config::Gate::RestartRequired => self.diag(
                "SH6013",
                Severity::Error,
                "the Cmd keys are not active yet: run `samehands scancode-map apply`, then Restart (not Shut down)",
            ),
            samehands_core::config::Gate::BelowHookOff => self.diag(
                "SH6013",
                Severity::Error,
                "below_hook = \"off\": M1 has no hook-only path, so Same Hands passes every key through",
            ),
            samehands_core::config::Gate::Open => {}
        }
        if self.facts.lock_disabled && translate {
            self.diag(
                "SH6010",
                Severity::Warning,
                "DisableLockWorkstation is set: system.lock_screen may fail",
            );
        }
        if advisory.input_hotkeys_enabled && translate {
            self.diag(
                "SH6012",
                Severity::Warning,
                "Windows input-language hotkeys (Left Alt+Shift / Ctrl+Shift) are on; Same Hands masks them, `samehands setup` can turn them off",
            );
        }
        let to_right_ctrl = kbo.desired_map.entries.iter().any(|e| e.to == Key::ControlRight.map_scan());
        if advisory.virtualbox_host_key_rctrl == Some(true) && to_right_ctrl {
            self.diag(
                "SH6014",
                Severity::Warning,
                "VirtualBox's Host key is Right Ctrl, which the Cmd key produces under the map: choose another Host key in VirtualBox",
            );
        }

        // ---- Stage 13: emit ---------------------------------------------------------------------
        // Windows' own shortcuts are the same in every part of an app, so no app is asked for the part.
        let counts = |m: &&Matcher| translate || m.focus_class.is_empty();
        let resolver = AppResolver {
            entries: ctxs
                .iter()
                .enumerate()
                .skip(1)
                .map(|(i, c)| ResolverEntry {
                    context: i as u16,
                    rank: c.rank,
                    matchers: c.matchers.iter().filter(counts).cloned().collect(),
                    mode: c.mode,
                    flags: if c.terminal { ctx_flags::TERMINAL } else { 0 },
                    label: c.name.clone(),
                })
                .filter(|e| !e.matchers.is_empty())
                .collect(),
        };
        let contexts: Vec<ContextInfo> = ctxs
            .iter()
            .map(|c| {
                let mut chain = Vec::new();
                if let Some(a) = &c.app {
                    chain.push(format!("app:{a}"));
                }
                for g in &c.groups {
                    chain.push(format!("group:{g}"));
                }
                chain.push("global".into());
                ContextInfo { name: c.name.clone(), chain, mode: c.mode, terminal: c.terminal }
            })
            .collect();
        let left_out = self.left_out(models);
        let config = EngineConfig {
            generation,
            host: self.host,
            below_hook: kbo.below_hook.clone(),
            keyboard: kbo.profile.clone(),
            keymap: std::mem::take(&mut self.keymap),
            resolver,
            engine,
            safety,
        };
        let file_names = self.files.iter().map(|f| f.name.clone()).collect();
        CompileOutput {
            config: Arc::new(config),
            habits,
            left_out,
            diagnostics: self.diags,
            rejected,
            keyboard: kbo,
            explain,
            contexts,
            file_names,
        }
    }

    // ---------------------------------------------------------------------------------------------

    /// The keyboards that are left alone: about each, the last file that says something counts.
    fn left_out(&mut self, models: &[FileModel]) -> Vec<String> {
        let mut out: Vec<&DevicePart> = Vec::new();
        for d in models.iter().flat_map(|m| &m.devices).filter(|d| d.enabled.is_some()) {
            out.retain(|o| !o.id.eq_ignore_ascii_case(&d.id));
            if d.enabled == Some(false) {
                out.push(d);
            }
        }
        if self.host == Os::Linux {
            return out.into_iter().map(|d| d.id.clone()).collect();
        }
        if let Some(d) = out.first() {
            let msg =
                format!("this system cannot tell keyboards apart: the device {} is not left alone", d.id);
            self.diag_at("SH6015", Severity::Info, msg, d.origin);
        }
        Vec::new()
    }

    fn merge_catalog(&mut self, models: &[FileModel], habits: Convention) {
        let mut decl = 0usize;
        for m in models {
            let counts = m.is_for(habits);
            for g in &m.groups {
                let idx = match self.groups.iter().position(|x| x.id == g.id) {
                    Some(i) => i,
                    None => {
                        decl += 1;
                        self.groups.push(MergedGroup { id: g.id.clone(), decl, ..Default::default() });
                        self.groups.len() - 1
                    }
                };
                let mg = &mut self.groups[idx];
                if let Some(p) = g.priority {
                    mg.priority = p;
                }
                if g.mode.is_some() {
                    mg.mode = g.mode;
                }
                if let Some(t) = &g.traits {
                    mg.traits = t.clone();
                }
                mg.add.extend(g.add.iter().cloned());
                mg.exclude.extend(g.exclude.iter().cloned());
                if let Some(list) = g.matchers.get(self.host) {
                    // Group matchers are unioned across layers.
                    mg.matchers.extend(list.iter().filter(|m| !m.is_inert()).cloned());
                }
                if counts {
                    mg.unbound.overlay(&g.unbound);
                }
            }
            for a in m.apps_on(self.host) {
                let idx = match self.apps.iter().position(|x| x.id == a.id) {
                    Some(i) => i,
                    None => {
                        self.apps.push(MergedApp { id: a.id.clone(), ..Default::default() });
                        self.apps.len() - 1
                    }
                };
                let ma = &mut self.apps[idx];
                if let Some(on) = a.enabled {
                    ma.off = !on;
                }
                for g in &a.groups {
                    if !ma.groups.contains(g) {
                        ma.groups.push(g.clone());
                    }
                }
                if a.mode.is_some() {
                    ma.mode = a.mode;
                }
                if let Some(list) = a.matchers.get(self.host) {
                    // An app has one identity: a higher layer replaces the matchers for this OS.
                    ma.matchers = list.iter().filter(|m| !m.is_inert()).cloned().collect();
                }
                if counts {
                    ma.unbound.overlay(&a.unbound);
                }
            }
            for a in &m.actions {
                let builtin_layer = a.layer == 0;
                let ma = self
                    .actions
                    .entry(a.id.clone())
                    .or_insert_with(|| MergedAction { id: a.id.clone(), ..Default::default() });
                if a.title.is_some() {
                    ma.title = a.title.clone();
                }
                if let Some(r) = a.kind_repeat {
                    ma.kind_repeat = r;
                }
                if let Some(f) = a.fire_on {
                    ma.fire_on = f;
                }
                if let Some(g) = a.applies_gui {
                    ma.applies_gui = g;
                }
                ma.impls.add(a);
                if builtin_layer && !a.aliases.is_empty() {
                    ma.aliases = a.aliases.clone();
                }
            }
            for s in &m.sessions {
                let idx = match self.sessions.iter().position(|x| x.name == s.name) {
                    Some(i) => i,
                    None => {
                        self.sessions.push(MergedSession {
                            name: s.name.clone(),
                            max_duration_ms: 30_000,
                            origin: s.origin,
                            ..Default::default()
                        });
                        self.sessions.len() - 1
                    }
                };
                let ms = &mut self.sessions[idx];
                if s.os.is_some() {
                    ms.os = s.os;
                }
                if s.hold.is_some() {
                    ms.hold = s.hold;
                }
                if s.start.is_some() {
                    ms.start = s.start;
                }
                if let Some(v) = s.release_owner {
                    ms.release_owner = v;
                }
                if let Some(v) = s.mask_bare_shift {
                    ms.mask_bare_shift = v;
                }
                if let Some(v) = s.max_duration_ms {
                    ms.max_duration_ms = v;
                }
                for (k, d) in &s.keys {
                    ms.keys.retain(|(kk, _)| kk != k);
                    if *d != SessionKeyDef::Remove {
                        ms.keys.push((*k, d.clone()));
                    }
                }
            }
        }
        for a in self.actions.values() {
            for al in &a.aliases {
                self.alias_of.insert(al.clone(), a.id.clone());
            }
        }
        // Sessions -> specs, of those that mean the same here.
        let mut specs = Vec::new();
        let mut sessions = self.sessions.clone();
        sessions.retain(|s| s.works_on(self.host));
        for s in &sessions {
            let (Some(hold), Some(start)) = (s.hold, s.start) else {
                self.diag_at(
                    "SH3012",
                    Severity::Error,
                    format!("session `{}` needs `os`, `hold` and `start`", s.name),
                    s.origin,
                );
                continue;
            };
            if s.keys.len() > 12 {
                self.diag_at(
                    "SH3019",
                    Severity::Error,
                    format!("session `{}` has more than 12 keys", s.name),
                    s.origin,
                );
                continue;
            }
            let mut keys = arrayvec::ArrayVec::new();
            for (k, d) in &s.keys {
                let sk = match d {
                    SessionKeyDef::Tap(c) => SessionKey::Tap(Stroke { mods: c.mods, key: c.key }),
                    SessionKeyDef::TapEnd(c) => SessionKey::TapEnd(Stroke { mods: c.mods, key: c.key }),
                    SessionKeyDef::TapOnce(c) => SessionKey::TapOnce(Stroke { mods: c.mods, key: c.key }),
                    SessionKeyDef::End => SessionKey::End,
                    SessionKeyDef::Pass => SessionKey::Pass,
                    SessionKeyDef::Swallow => SessionKey::Swallow,
                    SessionKeyDef::Remove => continue,
                };
                keys.push((*k, sk));
            }
            self.session_index.insert(s.name.clone(), specs.len() as u16);
            specs.push(SessionSpec {
                name: s.name.clone(),
                hold,
                start: Stroke { mods: start.mods, key: start.key },
                keys,
                release_owner: s.release_owner,
                mask_bare_shift: s.mask_bare_shift,
                max_duration_ms: s.max_duration_ms,
            });
        }
        self.keymap.sessions = specs;
    }

    /// Check the builtin of every impl in every file, bound or not, for every OS and scope (D34),
    /// so a typo is reported at startup and in CI, not only once a row binds the action. Lowering
    /// runs the same check on the impls it uses; the repeated SH3012 is deduplicated.
    fn check_builtins(&mut self, models: &[FileModel]) {
        for m in models {
            for a in &m.actions {
                let scoped = a.scoped.iter().flat_map(|s| s.imp.values());
                for imp in a.imp.values().chain(scoped) {
                    if matches!(imp.form, ImplForm::Builtin { .. }) {
                        let _ = self.builtin_call(imp);
                    }
                }
            }
        }
    }

    /// Look a `builtin` impl up in the one builtin table ([`Call::BUILTINS`]) and lower it with
    /// [`Call::from_builtin`]. SH3012 when the name is not a builtin, when a user or machine file
    /// names a builtin reserved for the built-in data, or when its `args` are wrong.
    fn builtin_call(&mut self, imp: &ImplDef) -> Option<Call> {
        let ImplForm::Builtin { name, command, op, reverse } = &imp.form else { return None };
        let msg = match Call::builtin_user_callable(name) {
            None => {
                // Names the docs mention that are not calls in this build: say what works instead.
                let hint = match name.as_str() {
                    "notify" => Some("write `unsupported = \"notify\"`".to_string()),
                    "run_script" => Some("write `seq` or `text`".to_string()),
                    "sleep" => Some("not built; `chord = \"sleep\"` taps the Sleep key".to_string()),
                    _ => crate::diag::did_you_mean(name, Call::BUILTINS.iter().map(|&(n, _)| n))
                        .map(|s| format!("did you mean `{s}`?")),
                };
                format!("unknown builtin `{name}`{}", hint.map(|h| format!(" ({h})")).unwrap_or_default())
            }
            Some(false) if imp.layer != 0 => format!("builtin `{name}` is reserved for the built-in data"),
            Some(_) => {
                let args = BuiltinArgs { command: command.as_deref(), op: op.as_deref(), reverse: *reverse };
                match Call::from_builtin(name, args) {
                    Ok(call) => return Some(call),
                    Err(BuiltinError::Arg { key, values }) => {
                        let values: Vec<String> = values.iter().map(|v| format!("\"{v}\"")).collect();
                        format!("builtin `{name}` needs `args.{key}` = {}", values.join(" | "))
                    }
                    Err(BuiltinError::Unknown) => format!("unknown builtin `{name}`"),
                }
            }
        };
        self.diag_at("SH3012", Severity::Error, msg, imp.origin);
        None
    }

    fn build_contexts(&mut self, global_unbound: &SlotPolicies) -> Vec<Ctx> {
        let mut out = vec![Ctx {
            name: "global".into(),
            app: None,
            groups: Vec::new(),
            mode: ContextMode::Active,
            terminal: false,
            matchers: Vec::new(),
            rank: 0,
            unbound: global_unbound.clone(),
        }];
        let groups = self.groups.clone();
        let group_by_id: HashMap<&str, &MergedGroup> = groups.iter().map(|g| (g.id.as_str(), g)).collect();
        let order_groups = |ids: &mut Vec<String>| {
            ids.sort_by(|a, b| {
                let ga = group_by_id.get(a.as_str());
                let gb = group_by_id.get(b.as_str());
                let ka = ga.map(|g| (-g.priority, g.decl)).unwrap_or((0, usize::MAX));
                let kb = gb.map(|g| (-g.priority, g.decl)).unwrap_or((0, usize::MAX));
                ka.cmp(&kb)
            });
        };
        let make_unbound = |chain_groups: &[String], app_unbound: Option<&SlotPolicies>| {
            let mut u = global_unbound.clone();
            // lowest priority first, so the highest-priority group wins per slot
            for g in chain_groups.iter().rev() {
                if let Some(gg) = group_by_id.get(g.as_str()) {
                    u.overlay(&gg.unbound);
                }
            }
            if let Some(a) = app_unbound {
                u.overlay(a);
            }
            u
        };
        let apps = self.apps.clone();
        for a in &apps {
            if a.matchers.is_empty() || a.off {
                continue;
            }
            let mut gs: Vec<String> = a.groups.clone();
            for g in &groups {
                if g.add.contains(&a.id) && !gs.contains(&g.id) {
                    gs.push(g.id.clone());
                }
            }
            gs.retain(|g| !groups.iter().any(|gg| gg.id == *g && gg.exclude.contains(&a.id)));
            for g in &gs {
                if !group_by_id.contains_key(g.as_str()) {
                    let msg = format!("app `{}` names an unknown group `{g}`", a.id);
                    self.diag("SH3003", Severity::Info, msg);
                }
            }
            order_groups(&mut gs);
            let mode =
                a.mode.or_else(|| gs.iter().find_map(|g| group_by_id.get(g.as_str()).and_then(|gg| gg.mode)));
            let terminal = gs.iter().any(|g| {
                group_by_id.get(g.as_str()).is_some_and(|gg| gg.traits.iter().any(|t| t == "terminal"))
            });
            out.push(Ctx {
                name: a.id.clone(),
                app: Some(a.id.clone()),
                unbound: make_unbound(&gs, Some(&a.unbound)),
                groups: gs,
                mode: mode.unwrap_or_default(),
                terminal,
                matchers: a.matchers.clone(),
                rank: 1000,
            });
        }
        for g in &groups {
            if g.matchers.is_empty() {
                continue;
            }
            let gs = vec![g.id.clone()];
            out.push(Ctx {
                name: format!("group:{}", g.id),
                app: None,
                unbound: make_unbound(&gs, None),
                groups: gs,
                mode: g.mode.unwrap_or_default(),
                terminal: g.traits.iter().any(|t| t == "terminal"),
                matchers: g.matchers.clone(),
                rank: (g.priority.max(0) as u32).min(999),
            });
        }
        out
    }

    fn scope_in(&self, s: &Scope, ctx: &Ctx) -> bool {
        match s {
            Scope::Global => true,
            Scope::App(a) => ctx.app.as_deref() == Some(a.as_str()),
            Scope::Group(g) => ctx.groups.iter().any(|x| x == g),
        }
    }

    fn rank_key(&self, c: &Candidate, b: &BindEntry, ctx: &Ctx) -> (u8, u8, i64, i64, u8, u8, u32) {
        let (spec, prio, decl) = match &b.scope {
            Scope::App(_) => (2u8, 0i64, 0i64),
            Scope::Group(g) => {
                let gg = self.groups.iter().find(|x| x.id == *g);
                let pos = ctx.groups.iter().position(|x| x == g).unwrap_or(usize::MAX) as i64;
                (1, gg.map(|x| x.priority).unwrap_or(0), -pos)
            }
            Scope::Global => (0, 0, 0),
        };
        (c.tier, spec, prio, decl, c.layer, c.os_specific, c.ordinal)
    }

    /// Stage 8 (reachability). Returns false if the entry cannot fire on this host now.
    fn reachable(&mut self, t: &Trigger, kbo: &KeyboardOutcome, o: Origin) -> bool {
        // A role that only waits for the Restart (desired but not live yet) is covered by
        // SH6011/SH6013; SH6005 is for roles no key will ever realize.
        let live = kbo.live_role.clone();
        let desired = kbo.desired_role.clone();
        let invisible = self.kb_settings.invisible.clone();
        let key_has = |role: Role, side: Option<Side>| {
            Key::all().any(|k| {
                let has = |r: Option<RoleSide>| {
                    r.is_some_and(|r| r.role() == role && side.is_none_or(|s| r.side() == s))
                };
                (has(live[k.index()]) || has(desired[k.index()])) && !invisible.contains(&k)
            })
        };
        let roles: Vec<(Role, Option<Side>)> = match t.key {
            TriggerKey::Key(_) => t.roles.iter().map(|r| (r, t.sides.side_of(r))).collect(),
            TriggerKey::Tap { role, side } => vec![(role, side)],
        };
        let here = self.host.title();
        for (role, side) in &roles {
            if *role == Role::Fn && invisible.contains(&Key::Fn) {
                let msg =
                    format!("this trigger needs Fn, which is invisible on {here} without a vendor driver");
                self.diag_at("SH6003", Severity::Warning, msg, o);
                return false;
            }
            if !key_has(*role, *side) {
                let what = match side {
                    Some(s) => RoleSide::new(*role, *s).name().to_string(),
                    None => role.name().to_string(),
                };
                self.diag_at(
                    "SH6005",
                    Severity::Warning,
                    format!(
                        "no key has the `{what}` role on this host, so \"{}\" never fires",
                        t.canonical()
                    ),
                    o,
                );
                return false;
            }
        }
        if let TriggerKey::Key(k) = t.key {
            if self.kb_settings.invisible.contains(&k) {
                self.diag_at("SH6003", Severity::Warning, format!("{} is invisible on {here}", k.code()), o);
                return false;
            }
            let classes = seen_as(t, self.host);
            let mut unreachable = None;
            if k == Key::KeyL && classes.has(ModClass::Win) && !self.facts.lock_disabled {
                unreachable = Some("Windows locks the PC on Win+L before any hook runs");
            }
            if k == Key::Delete && classes.has(ModClass::Ctrl) && classes.has(ModClass::Alt) {
                unreachable = Some("Ctrl+Alt+Delete is the secure attention sequence");
            }
            if let Some(why) = unreachable.filter(|_| self.host == Os::Windows) {
                self.diag_at(
                    "SH6002",
                    Severity::Error,
                    format!("\"{}\" can never be reached: {why}", t.canonical()),
                    o,
                );
                return false;
            }
        }
        true
    }

    // ---- Lowering (stage 9) ---------------------------------------------------------------------

    /// The chord does nothing, and a notice says so.
    fn not_available(&mut self, action: &MergedAction, id: &str) -> Binding {
        let title = action.title.as_deref().unwrap_or(id);
        let notice = self.notice(format!("{title} is not available on {}", self.host.title()));
        Binding::Unsupported { notice, pass: false }
    }

    fn notice(&mut self, text: String) -> u16 {
        if let Some(i) = self.notice_index.get(&text) {
            return *i;
        }
        let i = self.keymap.notices.len() as u16;
        self.keymap.notices.push(Arc::from(text.as_str()));
        self.notice_index.insert(text, i);
        i
    }

    fn intern_call(&mut self, c: Call) -> u16 {
        if let Some(i) = self.keymap.calls.iter().position(|x| *x == c) {
            return i as u16;
        }
        self.keymap.calls.push(c);
        (self.keymap.calls.len() - 1) as u16
    }

    fn intern_script(&mut self, s: Script) -> u16 {
        if let Some(i) = self.keymap.scripts.iter().position(|x| **x == s) {
            return i as u16;
        }
        self.keymap.scripts.push(Arc::new(s));
        (self.keymap.scripts.len() - 1) as u16
    }

    fn trigger_all_native(&self, t: &Trigger) -> bool {
        t.roles.iter().all(|r| r != Role::Opt || self.kb_settings.option_native)
    }

    /// Lower the winning candidate in a context. `None` = inactive (no row; the fallback applies).
    /// Also returns `explain`'s impl note and the fidelity of the impl that realizes an action.
    fn lower(
        &mut self,
        c: &Candidate,
        b: &BindEntry,
        ctx: &Ctx,
    ) -> (Option<BindingIdx>, String, Option<Fidelity>) {
        let t = c.trigger;
        let mut fidelity = None;
        let (bind, note) = match &c.value {
            BindValue::Unbind => (Binding::Empty, "unbind: the unbound policy applies".to_string()),
            BindValue::Block => (Binding::Swallow, "block".to_string()),
            BindValue::Passthrough => (self.passthrough(&t), "passthrough".to_string()),
            BindValue::Send(ch) => {
                let r = b.repeat.unwrap_or(Repeat::Native);
                (self.lower_chord(&t, *ch, r, FireOn::Press), "send".to_string())
            }
            BindValue::Text(text) => match self.lower_steps(&[SeqStep::Text(text.clone())], ctx, b.origin, 0)
            {
                Some(steps) => {
                    let idx = self.intern_script(Script { steps });
                    (
                        Binding::Script {
                            script: idx,
                            repeat: b.repeat.unwrap_or(Repeat::Once),
                            fire_on: FireOn::Press,
                        },
                        "text".into(),
                    )
                }
                None => return (None, "macro limits exceeded".into(), None),
            },
            BindValue::Seq(steps) => match self.lower_steps(steps, ctx, b.origin, 0) {
                Some(s) => {
                    (self.steps_binding(s, b.repeat.unwrap_or(Repeat::Once), FireOn::Press), "seq".into())
                }
                None => return (None, "macro not available here".into(), None),
            },
            BindValue::Action { id } => {
                let id = self.resolve_alias(id, b.origin);
                match self.lower_action(&id, &t, ctx, b, 0) {
                    Some((bind, note, f)) => {
                        fidelity = f;
                        (bind, note)
                    }
                    None => return (None, format!("{id}: not active"), None),
                }
            }
            BindValue::Inert(_) => return (None, "inactive".into(), None),
        };
        (Some(self.keymap.intern(bind)), note, fidelity)
    }

    fn resolve_alias(&mut self, id: &str, o: Origin) -> String {
        if self.actions.contains_key(id) {
            return id.to_string();
        }
        if let Some(canon) = self.alias_of.get(id).cloned() {
            self.diag_at("SH3005", Severity::Info, format!("`{id}` is an old name of `{canon}`"), o);
            return canon;
        }
        id.to_string()
    }

    fn passthrough(&self, t: &Trigger) -> Binding {
        if self.trigger_all_native(t) { Binding::Native } else { Binding::Materialize { exact: None } }
    }

    /// Lower an action in a context: the binding, `explain`'s impl note and the fidelity of the
    /// impl that realizes the action (`None` when none does: unsupported or gui-only here).
    fn lower_action(
        &mut self,
        id: &str,
        t: &Trigger,
        ctx: &Ctx,
        b: &BindEntry,
        depth: u8,
    ) -> Option<(Binding, String, Option<Fidelity>)> {
        let Some(action) = self.actions.get(id).cloned() else {
            if id.contains(':') && !id.starts_with("user.") {
                self.diag_at(
                    "SH3021",
                    Severity::Info,
                    format!("`{id}` is an app command no layer defines yet; the binding stays inert"),
                    b.origin,
                );
            } else {
                let hint = crate::diag::did_you_mean(id, self.actions.keys().map(|s| s.as_str()))
                    .map(|s| format!(" (did you mean `{s}`?)"))
                    .unwrap_or_default();
                self.diag_at("SH3002", Severity::Warning, format!("unknown action `{id}`{hint}"), b.origin);
            }
            return None;
        };
        let (imp, step) = self.find_impl(&action, ctx);
        let repeat = b.repeat.unwrap_or(if action.kind_repeat { Repeat::Native } else { Repeat::Once });
        let fire_on = action.fire_on;
        let Some(imp) = imp else {
            if action.applies_gui && ctx.terminal {
                return Some((
                    Binding::Empty,
                    format!("{id} is gui-only: no implementation in terminals"),
                    None,
                ));
            }
            let why = format!("{id}: no {} implementation", self.host.title());
            return Some((self.not_available(&action, id), why, None));
        };
        let note = format!("{id} -> {}", step);
        // config-spec §3.9: an impl that declares no fidelity is exact.
        let fidelity = imp.fidelity.unwrap_or_default();
        let binding = match &imp.form {
            ImplForm::Chord(ch) => self.lower_chord(t, *ch, repeat, fire_on),
            ImplForm::Seq(steps) => {
                let steps = self.lower_steps(steps, ctx, imp.origin, depth + 1)?;
                self.steps_binding(steps, repeat, fire_on)
            }
            ImplForm::Builtin { .. } => {
                let call = self.builtin_call(&imp)?;
                if call.works_on(self.host) {
                    Binding::Action { call: self.intern_call(call), repeat, fire_on }
                } else {
                    self.not_available(&action, id)
                }
            }
            ImplForm::Session(name) => match self.session_index.get(name) {
                Some(i) => Binding::Held { session: *i },
                None => {
                    self.diag_at(
                        "SH3012",
                        Severity::Error,
                        format!("session `{name}` does not exist"),
                        imp.origin,
                    );
                    return None;
                }
            },
            ImplForm::Unsupported(policy) => {
                let binding = match policy.as_str() {
                    "notify" => self.not_available(&action, id),
                    "block" => Binding::Swallow,
                    "passthrough" => self.passthrough(t),
                    other => {
                        if depth >= 1 {
                            self.diag_at(
                                "SH3014",
                                Severity::Error,
                                "an unsupported fallback chain is deeper than one level",
                                imp.origin,
                            );
                            return None;
                        }
                        let other = other.to_string();
                        let (bind, note, f) = self.lower_action(&other, t, ctx, b, depth + 1)?;
                        // A fallback is as faithful as its least faithful link.
                        return Some((bind, note, f.map(|f| f.max(fidelity))));
                    }
                };
                // A policy, not an implementation: nothing realizes the action here.
                return Some((binding, note, None));
            }
            ImplForm::HotKey(n) if self.host == Os::Macos => match new_mac_has(*n) {
                Some(chord) => self.lower_chord(t, chord, repeat, fire_on),
                None => self.not_available(&action, id),
            },
            // The Mac's own; its program does not do them yet (docs/mac.md).
            ImplForm::HostOnly(_) if self.host == Os::Macos => self.not_available(&action, id),
            ImplForm::HotKey(_) => {
                let msg = format!("`symbolic_hotkey` cannot run on {}", self.host.title());
                self.diag_at("SH3012", Severity::Error, msg, imp.origin);
                return None;
            }
            ImplForm::HostOnly(what) => {
                self.diag_at(
                    "SH3012",
                    Severity::Error,
                    format!("`{what}` cannot run on {}", self.host.title()),
                    imp.origin,
                );
                return None;
            }
            ImplForm::Later => return None,
        };
        Some((binding, note, Some(fidelity)))
    }

    /// Implementation lookup (config-spec §5.5).
    fn find_impl(&self, a: &MergedAction, ctx: &Ctx) -> (Option<ImplDef>, String) {
        let host = Host { os: self.host, has_session: &|name| self.session_index.contains_key(name) };
        let app = ctx.app.iter().cloned().map(Scope::App);
        let chain: Vec<Scope> = app.chain(ctx.groups.iter().cloned().map(Scope::Group)).collect();
        let found = a.impls.in_place(&chain, &host);
        if found.is_none() && a.applies_gui && ctx.terminal {
            return (None, "gui-only action in a terminal".into());
        }
        match found.or_else(|| a.impls.everywhere(&host)) {
            Some((i, wherefrom)) => (Some(i), wherefrom),
            None => (None, "no implementation".into()),
        }
    }

    fn lower_chord(&mut self, t: &Trigger, ch: OutChord, repeat: Repeat, fire_on: FireOn) -> Binding {
        let stroke = Stroke { mods: ch.mods, key: ch.key };
        if fire_on == FireOn::ReleaseAll {
            let idx = self.intern_script(Script { steps: vec![ScriptStep::Tap(stroke)] });
            return Binding::Script { script: idx, repeat: Repeat::Once, fire_on };
        }
        if let TriggerKey::Key(k) = t.key {
            // Identity rule (D15): host-visible physical chord == output, every role Native.
            if k == ch.key && self.trigger_all_native(t) && ch.mods.sided == 0 {
                let seen = seen_as(t, self.host);
                // Two keys that are the same modifier to an app are one too many, and Fn is none at all.
                let each_counts = seen.classes.count_ones() as usize == t.roles.iter().count();
                if each_counts && seen.classes == ch.mods.classes {
                    return Binding::Native;
                }
            }
            // Not to a modifier key: one that is down as long as the other key would be a different thing.
            if t.roles.is_empty() && ch.mods.is_empty() && !ch.key.is_modifier() {
                return Binding::Remap { key: ch.key };
            }
        }
        let mut strokes = arrayvec::ArrayVec::new();
        strokes.push(stroke);
        Binding::Keys { strokes, repeat }
    }

    /// Splice nested actions and convert to script steps; enforce macro caps.
    fn lower_steps(&mut self, steps: &[SeqStep], ctx: &Ctx, o: Origin, depth: u8) -> Option<Vec<ScriptStep>> {
        let mut out = Vec::new();
        for s in steps {
            match s {
                SeqStep::Chord(c) => out.push(ScriptStep::Tap(Stroke { mods: c.mods, key: c.key })),
                SeqStep::Text(t) => out.push(ScriptStep::Text(t.encode_utf16().collect())),
                SeqStep::Wait(ms) => out.push(ScriptStep::WaitMs(*ms)),
                SeqStep::Action(id) => {
                    if depth >= 2 {
                        self.diag_at("SH3014", Severity::Error, "nested actions go at most 2 levels deep", o);
                        return None;
                    }
                    let id = self.resolve_alias(id, o);
                    let Some(a) = self.actions.get(&id).cloned() else {
                        self.diag_at(
                            "SH3002",
                            Severity::Warning,
                            format!("unknown action `{id}` in a macro"),
                            o,
                        );
                        return None;
                    };
                    let (imp, _) = self.find_impl(&a, ctx);
                    match imp.map(|i| i.form) {
                        Some(ImplForm::Chord(c)) => {
                            out.push(ScriptStep::Tap(Stroke { mods: c.mods, key: c.key }))
                        }
                        Some(ImplForm::Seq(inner)) => {
                            out.extend(self.lower_steps(&inner, ctx, o, depth + 1)?)
                        }
                        _ => {
                            // A macro never runs halfway: the whole binding is unavailable here.
                            return None;
                        }
                    }
                }
            }
        }
        let st = &self.settings;
        let script = Script { steps: out.clone() };
        let waits: Vec<u32> =
            out.iter().filter_map(|s| if let ScriptStep::WaitMs(w) = s { Some(*w) } else { None }).collect();
        if out.len() as u32 > st.macro_max_steps
            || script.text_units() as u32 > st.macro_max_text
            || waits.iter().any(|w| *w > st.macro_max_wait_ms)
            || script.total_wait_ms() > st.macro_max_duration_ms
        {
            self.diag_at(
                "SH3016",
                Severity::Warning,
                "this macro exceeds a macro_max_* limit and is disabled",
                o,
            );
            return None;
        }
        Some(out)
    }

    fn steps_binding(&mut self, steps: Vec<ScriptStep>, repeat: Repeat, fire_on: FireOn) -> Binding {
        let only_taps = steps.iter().all(|s| matches!(s, ScriptStep::Tap(_)));
        if only_taps && steps.len() <= 4 && fire_on == FireOn::Press {
            let mut strokes = arrayvec::ArrayVec::new();
            for s in steps {
                if let ScriptStep::Tap(st) = s {
                    strokes.push(st);
                }
            }
            return Binding::Keys { strokes, repeat };
        }
        let idx = self.intern_script(Script { steps });
        Binding::Script { script: idx, repeat, fire_on }
    }

    // ---- Fallbacks (stage 10) -------------------------------------------------------------------

    fn fallback(&mut self, r: RoleSet, u: &SlotPolicies, _kbo: &KeyboardOutcome) -> BindingIdx {
        let lazy_held = r.contains(Role::Opt) && !self.kb_settings.option_native;
        let non_shift = r.without(Role::Shift);
        let policy = if let Some(exact) = u.combo(r) {
            Some(exact)
        } else if non_shift.is_empty() {
            None
        } else if r.contains(Role::Ctrl) && r.contains(Role::Cmd) {
            Some(u.ambiguous.unwrap_or(SlotPolicy::Block))
        } else if r.contains(Role::Win) {
            Some(u.win.unwrap_or(SlotPolicy::Passthrough))
        } else {
            let slot = |role: Role| -> SlotPolicy {
                match role {
                    Role::Cmd => u.cmd,
                    Role::Opt => u.opt,
                    Role::Ctrl => u.ctrl,
                    Role::Fn => u.fn_,
                    _ => None,
                }
                .unwrap_or(SlotPolicy::Translate)
            };
            let pols: Vec<SlotPolicy> = non_shift.iter().map(slot).collect();
            if pols.len() == 1 {
                Some(pols[0])
            } else {
                let rank = |p: &SlotPolicy| match p {
                    SlotPolicy::Block | SlotPolicy::Notify => 2,
                    SlotPolicy::Passthrough => 1,
                    _ => 0,
                };
                pols.into_iter().max_by_key(rank)
            }
        };
        // Modifiers that mean something else here say nothing about this system.
        let policy = policy.map(|p| match p {
            SlotPolicy::Materialize(os, m) if m.on(os, self.host).is_none() => SlotPolicy::Translate,
            p => p,
        });
        let b = match policy {
            None => Binding::Native,
            Some(SlotPolicy::Translate) | Some(SlotPolicy::Passthrough) => {
                if lazy_held {
                    Binding::Materialize { exact: None }
                } else {
                    Binding::Native
                }
            }
            Some(SlotPolicy::Materialize(_, m)) => Binding::Materialize { exact: Some(m) },
            Some(SlotPolicy::Block) => Binding::Swallow,
            Some(SlotPolicy::Notify) => {
                let here = self.host.title();
                let n = self.notice(format!("this chord does nothing on {here} (ambiguous Control+Cmd)"));
                Binding::Unsupported { notice: n, pass: false }
            }
        };
        self.keymap.intern(b)
    }

    // ---- Guardrails -----------------------------------------------------------------------------

    fn check_panic_chord(&mut self, ch: &[Key], kbo: &KeyboardOutcome, o: Origin) -> bool {
        let names: Vec<&str> = ch.iter().map(|k| k.code()).collect();
        for k in ch {
            let invisible = self.kb_settings.invisible.contains(k);
            let disabled = kbo.desired_map.produces(*k).is_none();
            let merged = kbo.merged.iter().any(|(a, b)| a == k || b == k);
            if invisible || disabled || merged {
                self.diag_at(
                    "SH9002",
                    Severity::Error,
                    format!(
                        "panic chord [{}] is unreachable ({} cannot be identified); the default stays",
                        names.join(", "),
                        k.code()
                    ),
                    o,
                );
                return false;
            }
        }
        if ch.len() == 1 {
            let k = ch[0];
            let essential = matches!(
                k.class(),
                KeyClass::Letter | KeyClass::Digit | KeyClass::Space | KeyClass::Modifier
            ) || matches!(
                k,
                Key::Enter
                    | Key::Backspace
                    | Key::Tab
                    | Key::Escape
                    | Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::ArrowUp
                    | Key::ArrowDown
            );
            if essential {
                self.diag_at(
                    "SH9002",
                    Severity::Error,
                    format!(
                        "a single-key panic chord on {} would reset the keyboard on every press",
                        k.code()
                    ),
                    o,
                );
                return false;
            }
            self.diag_at(
                "SH9012",
                Severity::Warning,
                format!("single-key panic chord {}: every press resets the keyboard and bindings on it never fire", k.code()),
                o,
            );
        }
        true
    }
}

/// What a new Mac has for one of its own shortcuts. The user may have changed it in the settings of the
/// Mac; Same Hands does not look there yet (docs/mac.md).
fn new_mac_has(hot_key: i64) -> Option<OutChord> {
    let chord = match hot_key {
        60 => "ctrl+space",
        61 => "ctrl+opt+space",
        64 => "cmd+space",
        _ => return None,
    };
    OutChord::parse(chord, Os::Macos).ok().map(|(c, _)| c)
}

/// Essential keys (config-spec §0.2): letters, digits, Space, Enter, Backspace, Tab, Escape, the
/// arrows, both Shift keys.
pub fn is_essential(k: Key) -> bool {
    matches!(k.class(), KeyClass::Letter | KeyClass::Digit | KeyClass::Space)
        || matches!(
            k,
            Key::Enter
                | Key::Backspace
                | Key::Tab
                | Key::Escape
                | Key::ArrowLeft
                | Key::ArrowRight
                | Key::ArrowUp
                | Key::ArrowDown
                | Key::ShiftLeft
                | Key::ShiftRight
        )
}

pub fn describe_value(v: &BindValue) -> String {
    match v {
        BindValue::Action { id } => id.clone(),
        BindValue::Unbind => "unbind".into(),
        BindValue::Block => "block".into(),
        BindValue::Passthrough => "passthrough".into(),
        BindValue::Send(c) => format!("send {}:{}", c.os.name(), c.canonical()),
        BindValue::Seq(s) => format!("seq ({} steps)", s.len()),
        BindValue::Text(_) => "text".into(),
        BindValue::Inert(w) => format!("inactive ({w})"),
    }
}

/// Human description of a lowered binding (what the system receives).
pub fn describe_binding(cfg: &EngineConfig, idx: BindingIdx) -> String {
    let km = &cfg.keymap;
    match km.binding(idx) {
        Binding::Empty => "no binding (the unbound policy applies)".into(),
        Binding::Native => "Native: the physical events pass untouched".into(),
        Binding::Materialize { exact: None } => "Materialize: Option becomes Alt, then the key passes".into(),
        Binding::Materialize { exact: Some(m) } => format!("Materialize exactly {m:?}, then the key passes"),
        Binding::Swallow => format!("Swallow: nothing reaches {}", cfg.host.title()),
        Binding::Remap { key } => format!("Remap: {} while held", key.code()),
        Binding::Keys { strokes, repeat } => {
            let s: Vec<String> = strokes
                .iter()
                .map(|s| OutChord { os: cfg.host, mods: s.mods, key: s.key }.pretty())
                .collect();
            format!(
                "Keys [{}] with exact modifiers ({})",
                s.join(", "),
                if *repeat == Repeat::Native { "repeats" } else { "once" }
            )
        }
        Binding::Script { script, fire_on, .. } => {
            let n = km.scripts.get(*script as usize).map(|s| s.steps.len()).unwrap_or(0);
            let when = if *fire_on == FireOn::ReleaseAll { ", after every key is up" } else { "" };
            format!("Script ({n} steps, typed with no modifier held{when})")
        }
        Binding::Held { session } => {
            let s = km.sessions.get(*session as usize);
            match s {
                Some(s) => {
                    format!("Held session `{}`: hold {:?}, tap {}", s.name, s.hold, s.start.key.chord_name())
                }
                None => "Held session".into(),
            }
        }
        Binding::Action { call, fire_on, .. } => {
            let c = km.calls.get(*call as usize).map(|c| format!("{c:?}")).unwrap_or_default();
            let when = if *fire_on == FireOn::ReleaseAll { " once every key is up" } else { "" };
            format!("Action {c}{when}")
        }
        Binding::Unsupported { notice, pass } => {
            let n = km.notices.get(*notice as usize).map(|s| s.to_string()).unwrap_or_default();
            format!("Unsupported: notice \"{n}\"{}", if *pass { ", key passes" } else { ", swallowed" })
        }
    }
}
