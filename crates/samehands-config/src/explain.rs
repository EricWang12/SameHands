//! `samehands explain` (config-spec §12): physical keys -> live roles -> context chain -> ranked
//! candidates -> lowered binding -> what the computer receives, each with its origin.

use crate::compile::{CompileOutput, describe_binding};
use crate::labels::esc_alone;
use samehands_core::context::AppFacts;
use samehands_core::keymap::ContextMode;
use samehands_core::role::{Role, RolePolicy, RoleSet};
use samehands_core::{Convention, EngineConfig, Key, Os, Trigger, TriggerKey};

#[derive(Clone, Debug)]
pub enum ContextSel {
    Global,
    App(String),
    /// An executable name and, optionally, the top-level window class (some apps match only their
    /// main window class, e.g. the browsers, so an exe alone can resolve to the global context).
    Exe(String, Option<String>),
    Group(String),
}

pub fn find_context(out: &CompileOutput, sel: &ContextSel) -> Result<u16, String> {
    match sel {
        ContextSel::Global => Ok(0),
        ContextSel::App(id) => {
            out.contexts.iter().position(|c| c.name == *id).map(|i| i as u16).ok_or_else(|| {
                let host = out.config.host;
                let by = if host == Os::Linux { "class" } else { "exe" };
                format!(
                    "no app `{id}` with a {} matcher (try `samehands explain ... --{by} <name>`)",
                    host.title()
                )
            })
        }
        ContextSel::Exe(exe, class) => {
            let facts = AppFacts {
                exe_name: exe.to_ascii_lowercase(),
                window_class: class.clone().unwrap_or_default(),
                ..Default::default()
            };
            Ok(out.config.resolver.resolve(&facts).0)
        }
        ContextSel::Group(g) => {
            let want = format!("group:{g}");
            out.contexts
                .iter()
                .position(|c| c.name == want || c.chain.contains(&want))
                .map(|i| i as u16)
                .ok_or_else(|| format!("no context contains group `{g}`"))
        }
    }
}

pub fn explain(
    out: &CompileOutput,
    chord: &str,
    sel: &ContextSel,
    all: bool,
    map_label: &str,
) -> Result<String, String> {
    let host = out.config.host;
    // With the computer's own shortcuts the question is about the other ones.
    let foreign = host.shortcuts().other();
    let (t, _) = Trigger::parse(chord, foreign).map_err(|e| format!("\"{chord}\": {e}"))?;
    let (style, own, other) = match foreign {
        Convention::Mac => ("mac", "Windows", "mac"),
        Convention::Win => ("windows", "Mac", "windows"),
    };
    if out.habits != foreign {
        return Ok(format!(
            "chord      {} ({style})\n\
             shortcuts  {own} shortcuts: nothing is translated. {} gets every key as the keyboard map delivers it\n\
             edit       shortcuts = \"{other}\" under [profile] in samehands.toml brings the {} shortcuts back\n",
            t.canonical(),
            host.title(),
            if foreign == Convention::Mac { "Mac" } else { "Windows" },
        ));
    }
    let ctx = find_context(out, sel)?;
    let cfg = &out.config;
    let kb = &cfg.keyboard;
    let mut s = String::new();
    s.push_str(&format!(
        "chord      {} ({style})   host {} · keyboard {} · map {}\n",
        t.canonical(),
        host.name(),
        kb.id,
        map_label
    ));

    // Physical keys and what the OS sees.
    let mut phys = Vec::new();
    let mut seen = Vec::new();
    let roles: Vec<Role> = match t.key {
        TriggerKey::Key(_) => t.roles.iter().collect(),
        TriggerKey::Tap { role, .. } => vec![role],
    };
    for r in &roles {
        let keys: Vec<Key> =
            Key::all().filter(|k| kb.role_of(*k).is_some_and(|rs| rs.role() == *r)).collect();
        if keys.is_empty() {
            phys.push(format!("({} has no key)", r.name()));
            continue;
        }
        let k = keys[0];
        let policy = match kb.policy(*r) {
            RolePolicy::Native => "Native",
            RolePolicy::Lazy => "Lazy",
        };
        phys.push(k.code().to_string());
        seen.push(format!("{} ({} {policy})", cfg.below_hook.os_key(k).code(), r.name()));
    }
    if let TriggerKey::Key(k) = t.key {
        phys.push(k.code().to_string());
        seen.push(cfg.below_hook.os_key(k).code().to_string());
    }
    s.push_str(&format!("physical   {}  ->  hook sees {}\n", phys.join(" + "), seen.join(" + ")));

    let info = &out.contexts[ctx as usize];
    let mode = format!("{:?}", info.mode).to_lowercase();
    s.push_str(&format!(
        "context    {}          mode {}{}\n",
        info.chain.join(" -> "),
        mode,
        if info.terminal { " · traits terminal" } else { "" }
    ));

    let rec = out.explain.iter().find(|r| r.context == ctx && r.trigger == t);
    match rec {
        Some(r) => {
            for (i, c) in r.candidates.iter().enumerate() {
                if i > 0 && !all {
                    s.push_str(&format!(
                        "           ({} lower-ranked candidate(s); --all lists them)\n",
                        r.candidates.len() - 1
                    ));
                    break;
                }
                let label = if i == 0 { "winner" } else { "lost" };
                let layer = match c.layer {
                    0 => "builtin",
                    3 => "user",
                    4 => "machine",
                    _ => "other",
                };
                s.push_str(&format!(
                    "{label:<10} {}   {layer} {}   tier {}   {}:{}:{}{}\n",
                    c.value,
                    c.scope,
                    c.tier,
                    out.file_name(&c.origin),
                    c.origin.line,
                    c.origin.col,
                    c.row_id.as_ref().map(|r| format!("   row {r}")).unwrap_or_default()
                ));
            }
            // The fidelity of the impl that realizes the winning action (design §6.1).
            let fidelity = r.fidelity.map(|f| format!("   fidelity {}", f.name())).unwrap_or_default();
            s.push_str(&format!("impl       {}{fidelity}\n", r.impl_note));
            let roles = match t.key {
                TriggerKey::Key(_) => t.roles,
                TriggerKey::Tap { .. } => samehands_core::RoleSet::EMPTY,
            };
            match r.binding {
                Some(b) if !cfg.keymap.binding(b).is_empty() => {
                    s.push_str(&format!("binding    {}\n", describe_binding(cfg, b)))
                }
                _ => s.push_str(&format!(
                    "binding    no binding here; the unbound policy gives: {}\n",
                    unbound(cfg, ctx, &t, roles)
                )),
            }
            s.push_str(
                "edit       copy the row into samehands.toml and change it, or write \"unbind\" / \"block\"\n",
            );
        }
        None => {
            let roles = match t.key {
                TriggerKey::Key(_) => t.roles,
                TriggerKey::Tap { .. } => samehands_core::RoleSet::EMPTY,
            };
            s.push_str("winner     (no binding: the unbound policy applies)\n");
            s.push_str(&format!("binding    {}\n", unbound(cfg, ctx, &t, roles)));
            s.push_str(&format!(
                "edit       add  \"{}\" = \"<action id>\"  under [bind] in samehands.toml\n",
                t.canonical()
            ));
        }
    }
    Ok(s)
}

/// What a chord without a binding does.
fn unbound(cfg: &EngineConfig, ctx: u16, t: &Trigger, roles: RoleSet) -> String {
    let table = cfg.keymap.context(ctx);
    if table.mode != ContextMode::Raw && esc_alone(t) {
        return "Esc alone, whatever keys are held".into();
    }
    describe_binding(cfg, table.fallback[roles.index()])
}

/// Role names for status output.
pub fn role_name(r: Role) -> &'static str {
    r.name()
}
