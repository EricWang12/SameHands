//! Data CI (config-spec §11.2): every built-in file loads with no error or warning, and the
//! built-in data + starter file compile cleanly once the default map is active.

use samehands_config::explain::{ContextSel, explain};
use samehands_config::model::Fidelity;
use samehands_config::parse::Parser;
use samehands_config::{
    AdvisoryFacts, CompileOutput, FileKind, HostFacts, Severity, SourceFile, builtin, compile, with_builtins,
};
use samehands_core::binding::{Binding, BuiltinArgs, BuiltinError, Call};
use samehands_core::context::AppFacts;
use samehands_core::keymap::ctx_flags;
use samehands_core::{Convention, Os, Trigger};
use toml::de::{DeTable, DeValue};

fn default_map() -> samehands_config::ScancodeMap {
    let out = compile(&builtin::sources(), &HostFacts::default(), &AdvisoryFacts::default(), 1, false);
    out.keyboard.desired_map.clone()
}

fn active_facts() -> HostFacts {
    HostFacts { active_map: Some(default_map()), ..HostFacts::default() }
}

#[test]
fn builtin_data_has_no_errors_or_warnings_with_map_active() {
    let out = compile(&builtin::sources(), &active_facts(), &AdvisoryFacts::default(), 1, false);
    let bad: Vec<String> =
        out.diagnostics.iter().filter(|d| d.severity >= Severity::Warning).map(|d| d.to_string()).collect();
    assert!(bad.is_empty(), "diagnostics:\n{}", bad.join("\n"));
    assert!(out.rejected.is_empty());
    assert_eq!(out.config.below_hook.gate, samehands_core::config::Gate::Open);
}

#[test]
fn starter_file_compiles_cleanly() {
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, builtin::STARTER)]);
    let out = compile(&files, &active_facts(), &AdvisoryFacts::default(), 1, false);
    let bad: Vec<String> =
        out.diagnostics.iter().filter(|d| d.severity >= Severity::Warning).map(|d| d.to_string()).collect();
    assert!(bad.is_empty(), "diagnostics:\n{}", bad.join("\n"));
}

#[test]
fn without_map_the_gate_is_closed() {
    let out = compile(&builtin::sources(), &HostFacts::default(), &AdvisoryFacts::default(), 1, false);
    assert_eq!(out.config.below_hook.gate, samehands_core::config::Gate::RestartRequired);
    assert!(out.diagnostics.iter().any(|d| d.code == "SH6013"));
    assert_eq!(default_map().to_hex(), "00000000 00000000 02000000 1DE05BE0 00000000");
}

#[test]
fn explain_reference_chords() {
    let user = include_str!("fixtures/customized.toml");
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, user)]);
    let out = compile(&files, &active_facts(), &AdvisoryFacts::default(), 1, true);
    let ex = |chord: &str, sel: ContextSel| explain(&out, chord, &sel, true, "Active").unwrap();
    let s = ex("cmd+c", ContextSel::Global);
    assert!(s.contains("edit.copy") && s.contains("Native"), "{s}");
    let s = ex("cmd+c", ContextSel::App("windows-terminal".into()));
    assert!(s.contains("Ctrl+Insert"), "{s}");
    let s = ex("cmd+space", ContextSel::Global);
    assert!(s.contains("win_space"), "{s}");
    let s = ex("shift+cmd+4", ContextSel::Global);
    assert!(s.contains("Win+Shift+S"), "{s}");
    let s = ex("ctrl+cmd+q", ContextSel::Global);
    assert!(s.contains("Lock"), "{s}");
    let s = ex("opt+cmd+left", ContextSel::App("chrome".into()));
    assert!(s.contains("window.snap_left") && s.contains("tab.prev"), "{s}");
    let s = ex("cmd+d", ContextSel::App("explorer".into()));
    assert!(s.contains("Swallow"), "{s}");
    let s = ex("cmd+z", ContextSel::App("windows-terminal".into()));
    assert!(s.contains("Swallow"), "{s}");
    let s = ex("f19", ContextSel::Global);
    assert!(s.contains("after every key is up"), "{s}");
    let s = ex("cmd+escape", ContextSel::Global);
    assert!(s.contains("Esc alone"), "{s}");
    let s = ex("cmd+k", ContextSel::App("windows-terminal".into()));
    assert!(s.contains("Swallow"), "{s}");
}

#[test]
fn user_overrides_win() {
    let user = r#"
version = 1
[bind]
"cmd+h"     = "unbind"
"cmd+e"     = "block"
"opt+space" = "launcher.open"
[rows]
disable = ["E11"]
enable  = ["KY02"]
"#;
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, user)]);
    let out = compile(&files, &active_facts(), &AdvisoryFacts::default(), 1, true);
    assert_eq!(out.errors(), 0, "{:?}", out.diagnostics);
    let ex = |chord: &str| explain(&out, chord, &ContextSel::Global, true, "Active").unwrap();
    assert!(ex("cmd+h").contains("unbind"));
    assert!(ex("cmd+e").contains("Swallow"));
    assert!(ex("opt+space").contains("Win+S"));
    assert!(ex("ctrl+space").contains("no binding"));
    assert!(ex("f13").contains("Win+Shift+S"));
}

#[test]
fn diagnostics_for_mistakes() {
    let user = r#"
version = 1
[bind]
"cmd+kk" = "edit.copy"
"cmd+j"  = "edit.copyy"
"opt+delete" = "text.delete_word_forward"
"cmd+y" = { action = "edit.copy", colour = "red" }
"cmd+u" = { launch = "notepad" }
[engin]
x = 1
"#;
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, user)]);
    let out = compile(&files, &active_facts(), &AdvisoryFacts::default(), 1, false);
    let codes: Vec<&str> = out.diagnostics.iter().map(|d| d.code).collect();
    for c in ["SH3001", "SH3002", "SH3006", "SH2003", "SH3015", "SH2002"] {
        assert!(codes.contains(&c), "missing {c} in {codes:?}");
    }
    // A broken edit never takes the built-in row away.
    assert!(out.diagnostics.iter().all(|d| d.file.is_empty() || d.file == "samehands.toml"));
}

#[test]
fn syntax_error_rejects_file() {
    let files =
        with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, "version = 1\n[bind\n")]);
    let out = compile(&files, &active_facts(), &AdvisoryFacts::default(), 1, false);
    assert_eq!(out.rejected.len(), 1);
    assert!(out.diagnostics.iter().any(|d| d.code == "SH1001"));
}

#[test]
fn panic_chord_guardrails() {
    let user = "version = 1\n[safety]\npanic_chords = []\n";
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, user)]);
    let out = compile(&files, &active_facts(), &AdvisoryFacts::default(), 1, false);
    assert!(out.diagnostics.iter().any(|d| d.code == "SH9001"));
    assert_eq!(out.config.safety.panic_chords.len(), 1);
}

// ---- Fidelity in `explain` (design §6.1, config-spec §3.9) ---------------------------------------

fn compile_user(user: &str, want_explain: bool) -> CompileOutput {
    let files = with_builtins(vec![SourceFile::new("samehands.toml", FileKind::User, user)]);
    compile(&files, &active_facts(), &AdvisoryFacts::default(), 1, want_explain)
}

/// The `impl` line of an `explain` report.
fn impl_line(report: &str) -> &str {
    report.lines().find(|l| l.starts_with("impl ")).unwrap_or_else(|| panic!("no impl line:\n{report}"))
}

/// The fidelity the built-in catalog gives the impl of `action` that `step` names (the lookup
/// step in explain's impl note, e.g. `catalog impl.windows` or `catalog scoped app:chrome`),
/// read with the parser alone; `exact` when the impl declares none.
fn catalog_fidelity(action: &str, step: &str) -> Fidelity {
    let mut diags = Vec::new();
    let mut ordinal = 0;
    let mut found = None;
    for (i, f) in builtin::sources().iter().enumerate() {
        let m = Parser::new(i, f, &mut diags, &mut ordinal).parse(&f.text);
        for a in m.actions.iter().filter(|a| a.id == action) {
            let imp = match step.strip_prefix("catalog scoped ") {
                Some(scope) => a
                    .scoped
                    .iter()
                    .rev()
                    .find(|s| s.scope.describe() == scope)
                    .and_then(|s| s.imp.get(Os::Windows).cloned()),
                None if step == "catalog impl.windows" => a.imp.get(Os::Windows).cloned(),
                None => panic!("`{step}` is not a catalog impl"),
            };
            // The last definition wins, as when the compiler merges the catalog.
            found = imp.or(found);
        }
    }
    let imp = found.unwrap_or_else(|| panic!("the catalog has no {step} for {action}"));
    imp.fidelity.unwrap_or_default()
}

#[test]
fn explain_shows_the_fidelity_of_app_quit_in_chrome() {
    let out = compile_user(builtin::STARTER, true);
    let report = explain(&out, "cmd+q", &ContextSel::App("chrome".into()), false, "Active").unwrap();
    let line = impl_line(&report);
    let (_, rest) =
        line.split_once("app.quit -> ").unwrap_or_else(|| panic!("app.quit does not win:\n{report}"));
    let step = rest.split("   ").next().unwrap();
    // Read from the data rather than written here (today: `close`, the rating of `quit_app` in
    // data/catalog/actions/window.toml), so re-rating the impl keeps this test meaningful.
    let want = catalog_fidelity("app.quit", step);
    assert!(
        line.ends_with(&format!("   fidelity {}", want.name())),
        "want fidelity {}:\n{report}",
        want.name()
    );
}

#[test]
fn explain_shows_fidelity_only_where_an_impl_realizes_the_action() {
    let user = r#"
version = 1
[action."user.approx"]
title = "Approximate"
impl.windows = { chord = "ctrl+shift+f1", fidelity = "approximate" }
[action."user.plain"]
title = "Undeclared"
impl.windows = { chord = "ctrl+shift+f2" }
[action."user.blocked"]
title = "Blocked"
impl.windows = { unsupported = "block" }
[action."user.close_via_plain"]
title = "Fallback rated close"
impl.windows = { unsupported = "user.plain", fidelity = "close" }
[action."user.via_approx"]
title = "Fallback, unrated"
impl.windows = { unsupported = "user.approx" }
[bind]
"f20"       = "user.approx"
"f21"       = "user.plain"
"f22"       = "user.blocked"
"f23"       = "block"
"f24"       = "user.close_via_plain"
"shift+f24" = "user.via_approx"
"#;
    let out = compile_user(user, true);
    let bad: Vec<String> =
        out.diagnostics.iter().filter(|d| d.severity >= Severity::Warning).map(|d| d.to_string()).collect();
    assert!(bad.is_empty(), "diagnostics:\n{}", bad.join("\n"));
    let ex = |chord: &str| explain(&out, chord, &ContextSel::Global, false, "Active").unwrap();
    for (chord, want) in [
        ("f20", Some("approximate")),
        ("f21", Some("exact")), // no `fidelity` written: exact (config-spec §3.9)
        ("f22", None),          // `unsupported = "block"` is a policy, not an implementation
        ("f23", None),          // not an action
        ("f24", Some("close")), // a fallback is as faithful as its least faithful link
        ("shift+f24", Some("approximate")),
    ] {
        let report = ex(chord);
        let line = impl_line(&report);
        match want {
            Some(f) => assert!(line.ends_with(&format!("   fidelity {f}")), "{chord}: want {f}:\n{report}"),
            None => assert!(!line.contains("fidelity"), "{chord}: want no fidelity:\n{report}"),
        }
    }
}

// ---- Builtin names (D34, config-spec §9.2) --------------------------------------------------------

/// The `args` of a builtin impl, as written in the raw TOML.
#[derive(Debug, Default)]
struct RawArgs {
    command: Option<String>,
    op: Option<String>,
    reverse: bool,
}

impl RawArgs {
    fn get(&self) -> BuiltinArgs<'_> {
        BuiltinArgs { command: self.command.as_deref(), op: self.op.as_deref(), reverse: self.reverse }
    }
}

/// Every `builtin = "<name>"` in a TOML file, wherever it sits (`impl.<os>` for every OS, scoped
/// impls, sub-tables), as (path, name, args). It reads the raw TOML rather than the parser's
/// model, so an impl the parser skips (an OS it ignores, say) is still checked.
fn builtins_in(text: &str) -> Vec<(String, String, RawArgs)> {
    fn get<'a, 'i>(t: &'a DeTable<'i>, key: &str) -> Option<&'a DeValue<'i>> {
        t.iter().find(|(k, _)| k.get_ref().as_ref() == key).map(|(_, v)| v.get_ref())
    }
    fn walk(path: &str, v: &DeValue<'_>, out: &mut Vec<(String, String, RawArgs)>) {
        if let Some(t) = v.as_table() {
            if let Some(name) = get(t, "builtin").and_then(|b| b.as_str()) {
                let args = get(t, "args").and_then(|a| a.as_table());
                let arg = |k: &str| args.and_then(|a| get(a, k));
                let args = RawArgs {
                    command: arg("command").and_then(|v| v.as_str()).map(str::to_string),
                    op: arg("op").and_then(|v| v.as_str()).map(str::to_string),
                    reverse: arg("reverse").and_then(|v| v.as_bool()).unwrap_or(false),
                };
                out.push((path.to_string(), name.to_string(), args));
            }
            for (k, v) in t.iter() {
                let k: &str = k.get_ref().as_ref();
                let k = if k.contains('.') { format!("\"{k}\"") } else { k.to_string() };
                let p = if path.is_empty() { k } else { format!("{path}.{k}") };
                walk(&p, v.get_ref(), out);
            }
        } else if let Some(a) = v.as_array() {
            for (i, v) in a.iter().enumerate() {
                walk(&format!("{path}[{i}]"), v.get_ref(), out);
            }
        }
    }
    let root = DeTable::parse(text).unwrap_or_else(|e| panic!("TOML: {}", e.message())).into_inner();
    let mut out = Vec::new();
    walk("", &DeValue::Table(root), &mut out);
    out
}

#[test]
fn builtin_walk_reaches_every_os_and_scoped_impls() {
    let text = r#"
version = 1
[action."x.one"]
impl.windows = { builtin = "lock" }
impl.macos   = { builtin = "lokc" }
impl.linux   = { builtin = "linux_only" }
[[action."x.one".scoped]]
scope        = "app:chrome"
impl.windows = { builtin = "quit_ap" }
impl.macos   = { builtin = "samehands", args = { op = "reload" } }
[action."x.two".impl.windows]
builtin = "syscommand"
args    = { command = "close" }
"#;
    let mut got: Vec<String> = builtins_in(text).iter().map(|(p, n, _)| format!("{p} = {n}")).collect();
    got.sort();
    assert_eq!(
        got,
        [
            r#"action."x.one".impl.linux = linux_only"#,
            r#"action."x.one".impl.macos = lokc"#,
            r#"action."x.one".impl.windows = lock"#,
            r#"action."x.one".scoped[0].impl.macos = samehands"#,
            r#"action."x.one".scoped[0].impl.windows = quit_ap"#,
            r#"action."x.two".impl.windows = syscommand"#,
        ]
    );
    let two = builtins_in(text).into_iter().find(|(_, n, _)| n == "syscommand").unwrap();
    assert_eq!(two.2.get().command, Some("close"));
}

#[test]
fn every_builtin_in_the_catalog_is_known_and_lowers() {
    let mut checked = 0;
    let mut bad = Vec::new();
    for (file, text) in builtin::FILES {
        for (path, name, args) in builtins_in(text) {
            checked += 1;
            if let Err(e) = Call::from_builtin(&name, args.get()) {
                bad.push(format!("{file}: {path}: builtin `{name}` with {args:?}: {e:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "not in Call::BUILTINS, or wrong args:\n{}", bad.join("\n"));
    assert!(checked > 0, "the walk found no builtin at all");
}

/// Every builtin with every value its `args` take: (name, the `args` TOML, the call it lowers to).
fn every_builtin() -> Vec<(&'static str, String, Call)> {
    let mut out = Vec::new();
    for &(name, _) in Call::BUILTINS {
        let plain = BuiltinArgs::default();
        match Call::from_builtin(name, plain) {
            Ok(call) => {
                out.push((name, String::new(), call));
                if let Ok(rev) = Call::from_builtin(name, BuiltinArgs { reverse: true, ..plain })
                    && rev != call
                {
                    out.push((name, ", args = { reverse = true }".into(), rev));
                }
            }
            Err(BuiltinError::Arg { key, values }) => {
                for &v in values {
                    let args = match key {
                        "command" => BuiltinArgs { command: Some(v), ..plain },
                        "op" => BuiltinArgs { op: Some(v), ..plain },
                        other => panic!("`{name}` asks for args.{other}"),
                    };
                    let call = Call::from_builtin(name, args).unwrap_or_else(|e| panic!("{name} {v}: {e:?}"));
                    out.push((name, format!(", args = {{ {key} = \"{v}\" }}"), call));
                }
            }
            Err(BuiltinError::Unknown) => panic!("`{name}` is listed in Call::BUILTINS but does not lower"),
        }
    }
    out
}

#[test]
fn every_builtin_lowers_to_a_call_through_the_compiler() {
    let cases = every_builtin();
    // One user action per builtin and argument value, written for both OSes, each bound to its
    // own chord.
    let triggers: Vec<String> = ["", "shift+", "ctrl+", "ctrl+shift+"]
        .iter()
        .flat_map(|m| (20..=24).map(move |n| format!("{m}f{n}")))
        .collect();
    assert!(cases.len() <= triggers.len(), "add more test triggers");
    let mut user = String::from("version = 1\n");
    for (i, (name, args, _)) in cases.iter().enumerate() {
        user.push_str(&format!(
            "[action.\"user.b{i}\"]\ntitle = \"b{i}\"\nimpl.windows = {{ builtin = \"{name}\"{args} }}\nimpl.macos = {{ builtin = \"{name}\"{args} }}\n"
        ));
    }
    user.push_str("[bind]\n");
    for (i, t) in triggers.iter().take(cases.len()).enumerate() {
        user.push_str(&format!("\"{t}\" = \"user.b{i}\"\n"));
    }
    let out = compile_user(&user, true);
    let bad: Vec<String> =
        out.diagnostics.iter().filter(|d| d.severity >= Severity::Warning).map(|d| d.to_string()).collect();
    assert!(bad.is_empty(), "diagnostics:\n{}\n{user}", bad.join("\n"));
    let km = &out.config.keymap;
    for ((name, args, want), t) in cases.iter().zip(&triggers) {
        let (trigger, _) = Trigger::parse(t, Convention::Mac).unwrap();
        let rec = out.explain.iter().find(|r| r.context == 0 && r.trigger == trigger).unwrap();
        let binding = rec.binding.map(|b| km.binding(b).clone());
        let call = match binding {
            Some(Binding::Action { call, .. }) => km.calls[call as usize],
            Some(Binding::Unsupported { .. }) if !want.works_on(Os::Windows) => continue,
            other => panic!("builtin `{name}`{args} lowered to {other:?}"),
        };
        assert_eq!(call, *want, "builtin `{name}`{args}");
    }
}

#[test]
fn builtin_mistakes_are_reported_even_when_unbound() {
    let user = r#"
version = 1
[action."user.typo"]
impl.windows = { builtin = "minimise_app_windows" }
[action."user.typo_macos"]
impl.macos = { builtin = "hide_ap" }
[[action."user.typo_scoped".scoped]]
scope        = "app:chrome"
impl.windows = { builtin = "quit_ap" }
[action."user.notify"]
impl.windows = { builtin = "notify" }
[action."user.run_script"]
impl.windows = { builtin = "run_script" }
[action."user.sleep"]
impl.windows = { builtin = "sleep" }
[action."user.no_command"]
impl.windows = { builtin = "syscommand" }
[action."user.bad_op"]
impl.windows = { builtin = "samehands", args = { op = "quit" } }
[action."user.fine"]
impl.windows = { builtin = "hide_app" }
impl.macos   = { builtin = "samehands", args = { op = "reload" } }
"#;
    let out = compile_user(user, false);
    let sh3012: Vec<String> = out
        .diagnostics
        .iter()
        .filter(|d| d.code == "SH3012")
        .inspect(|d| assert_eq!((d.file.as_str(), d.severity), ("samehands.toml", Severity::Error), "{d}"))
        .map(|d| format!("{}: {}", d.line, d.message))
        .collect();
    let all = sh3012.join("\n");
    for want in [
        "4: unknown builtin `minimise_app_windows` (did you mean `minimize_app_windows`?)",
        "6: unknown builtin `hide_ap` (did you mean `hide_app`?)",
        "9: unknown builtin `quit_ap` (did you mean `quit_app`?)",
        "11: unknown builtin `notify` (write `unsupported = \"notify\"`)",
        "13: unknown builtin `run_script` (write `seq` or `text`)",
        "15: unknown builtin `sleep` (not built; `chord = \"sleep\"` taps the Sleep key)",
        "17: builtin `syscommand` needs `args.command` = \"minimize\" | \"maximize_toggle\" | \"fullscreen_toggle\" | \"close\"",
        "19: builtin `samehands` needs `args.op` = \"pause_toggle\" | \"reload\" | \"reset_keyboard\" | \"show_status\"",
    ] {
        assert!(sh3012.iter().any(|d| d == want), "missing `{want}` in:\n{all}");
    }
    assert_eq!(sh3012.len(), 8, "one SH3012 per broken impl, none for user.fine:\n{all}");
    assert!(
        out.diagnostics.iter().all(|d| d.file != "samehands.toml" || d.code == "SH3012"),
        "{:?}",
        out.diagnostics
    );
}

#[test]
fn a_builtin_typo_in_unbound_catalog_data_fails_the_data_checks() {
    // The reviewers' probe: a typo on a catalog action that no row binds used to pass CI with no
    // diagnostic. An extra built-in file stands in for the edited catalog.
    let probe = r#"version = 1
[action."window.probe"]
title = "Probe"
impl.windows = { builtin = "syscomand", args = { command = "minimize" } }
impl.macos   = { builtin = "samehnds", args = { op = "reload" } }
"#;
    let mut files = builtin::sources();
    files.push(SourceFile::new("data/catalog/actions/probe.toml", FileKind::Builtin, probe));
    let out = compile(&files, &active_facts(), &AdvisoryFacts::default(), 1, false);
    let mut got: Vec<String> = out
        .diagnostics
        .iter()
        .filter(|d| d.severity >= Severity::Warning)
        .map(|d| format!("{}:{} {} {}", d.file, d.line, d.code, d.message))
        .collect();
    got.sort();
    assert_eq!(
        got,
        [
            "data/catalog/actions/probe.toml:4 SH3012 unknown builtin `syscomand` (did you mean `syscommand`?)",
            "data/catalog/actions/probe.toml:5 SH3012 unknown builtin `samehnds` (did you mean `samehands`?)",
        ]
    );
    let walked: Vec<bool> =
        builtins_in(probe).iter().map(|(_, n, a)| Call::from_builtin(n, a.get()).is_ok()).collect();
    assert_eq!(walked, [false, false]);
}

#[test]
fn a_bound_broken_builtin_is_reported_once_and_stays_inactive() {
    let user = r#"
version = 1
[action."user.broken"]
title = "Broken"
impl.windows = { builtin = "hide_ap" }
[bind]
"f20" = "user.broken"
"#;
    let out = compile_user(user, true);
    let n = out.diagnostics.iter().filter(|d| d.code == "SH3012").count();
    assert_eq!(n, 1, "{:?}", out.diagnostics);
    // As before the startup check: the binding is inactive and the unbound policy applies.
    let report = explain(&out, "f20", &ContextSel::Global, false, "Active").unwrap();
    assert!(impl_line(&report).contains("user.broken: not active"), "{report}");
    assert!(report.contains("no binding here; the unbound policy gives: Native"), "{report}");
}

/// A user file with a terminal inside the editor `ed.exe`, and what an unlisted chord does in it.
fn chord_in_ed(unbound: &str, chord: &str) -> String {
    let user = format!(
        "version = 1\n[app.ed]\nmatch.windows = {{ exe = [\"ed.exe\"], focus_class = [\"term\"] }}\n[app.ed.unbound]\n{unbound}\n"
    );
    let out = compile_user(&user, true);
    let bad: Vec<_> = out.diagnostics.iter().filter(|d| d.severity >= Severity::Warning).collect();
    assert!(bad.is_empty(), "{bad:?}");
    unlisted(&out, "ed", chord)
}

/// The binding of a chord no row claims in that app: "Native", "Swallow".
fn unlisted(out: &CompileOutput, app: &str, chord: &str) -> String {
    let report = explain(out, chord, &ContextSel::App(app.into()), true, "Active").unwrap();
    assert!(report.contains("the unbound policy applies"), "{report}");
    let line = report.lines().find_map(|l| l.strip_prefix("binding")).unwrap();
    line.trim().split(|c: char| !c.is_alphanumeric()).next().unwrap().to_string()
}

#[test]
fn a_combination_can_have_a_policy_of_its_own() {
    let only_cmd = "cmd = \"block\"\n\"shift+cmd\" = \"passthrough\"";
    assert_eq!(chord_in_ed(only_cmd, "cmd+f8"), "Swallow");
    assert_eq!(chord_in_ed(only_cmd, "shift+cmd+f8"), "Native");
    // Exactly these keys: with Option too the strictest single policy decides, as before.
    assert_eq!(chord_in_ed(only_cmd, "opt+cmd+f8"), "Swallow");
    assert_eq!(chord_in_ed(only_cmd, "opt+shift+cmd+f8"), "Swallow");
    // The order does not matter, and the combination wins the other way round as well.
    assert_eq!(chord_in_ed("\"cmd+shift\" = \"block\"", "shift+cmd+f8"), "Swallow");
    assert_eq!(chord_in_ed("\"cmd+shift\" = \"block\"", "cmd+f8"), "Native");
}

#[test]
fn a_users_policy_for_a_combination_replaces_the_shipped_one() {
    let shipped = SourceFile::new(
        "data/x.toml",
        FileKind::Builtin,
        "version = 1\n[app.ed]\nmatch.windows = { exe = [\"ed.exe\"] }\n[app.ed.unbound]\n\"shift+cmd\" = \"block\"\n\"opt+cmd\" = \"block\"\n",
    );
    let mut files = builtin::sources();
    files.push(shipped);
    let user = "version = 1\n[app.ed.unbound]\n\"cmd+shift\" = \"translate\"\n";
    files.push(SourceFile::new("samehands.toml", FileKind::User, user));
    let out = compile(&files, &active_facts(), &AdvisoryFacts::default(), 1, true);
    assert_eq!(unlisted(&out, "ed", "shift+cmd+f8"), "Native");
    assert_eq!(unlisted(&out, "ed", "opt+cmd+f8"), "Swallow");
}

#[test]
fn mistakes_in_a_policy_for_a_combination_are_reported() {
    let codes = |unbound: &str| -> Vec<&str> {
        let out = compile_user(&format!("version = 1\n[profile.unbound]\n{unbound}\n"), false);
        out.diagnostics.iter().filter(|d| d.severity >= Severity::Warning).map(|d| d.code).collect()
    };
    for typo in ["\"shift+cdm\" = \"block\"", "\"shift+cmd+k\" = \"block\"", "shift = \"block\""] {
        assert_eq!(codes(typo), ["SH2002"], "{typo}");
    }
    assert_eq!(codes("\"shift+cmd\" = \"blok\""), ["SH2001"]);
}

#[test]
fn a_control_alone_does_not_name_an_app() {
    let user =
        "version = 1\n[app.any-terminal]\nmatch.windows = { focus_class = [\"xterm-helper-textarea\"] }\n";
    let out = compile_user(user, false);
    let bad: Vec<_> = out.diagnostics.iter().filter(|d| d.severity >= Severity::Warning).collect();
    assert_eq!(bad.iter().map(|d| d.code).collect::<Vec<_>>(), ["SH3018"], "{bad:?}");
    assert!(bad[0].message.contains("exe, class or path"), "{}", bad[0].message);
}

#[test]
fn an_app_switched_off_is_like_one_nobody_described() {
    let front = |user: &str| {
        let out = compile_user(user, false);
        let bad: Vec<_> = out.diagnostics.iter().filter(|d| d.severity >= Severity::Warning).collect();
        assert!(bad.is_empty(), "{bad:?}");
        let facts = AppFacts { exe_name: "windowsterminal.exe".into(), ..Default::default() };
        let (context, _, flags, label) = out.config.resolver.resolve(&facts);
        (context, flags, label.to_string())
    };
    let on = front("version = 1\n");
    assert_eq!((on.1, on.2.as_str()), (ctx_flags::TERMINAL, "windows-terminal"));
    let off = "version = 1\n[app.windows-terminal]\nenabled = false\n";
    assert_eq!(front(off), (0, 0, "global".to_string()));
    // Rows for it wait in the file.
    assert_eq!(front(&format!("{off}[app.windows-terminal.bind]\n\"cmd+j\" = \"block\"\n")).0, 0);
    assert_eq!(front(&off.replace("false", "true")), on);
    let typo = compile_user(&off.replace("false", "\"no\""), false);
    assert!(typo.diagnostics.iter().any(|d| d.code == "SH2001"), "{:?}", typo.diagnostics);
}
