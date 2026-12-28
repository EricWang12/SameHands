//! The commands on Windows (config-spec §12).

use crate::common::{self, ConfigCmd, DataCmd, Format, Out};
use clap::{Parser, Subcommand, ValueEnum};
use samehands_config::explain::ContextSel;
use samehands_config::summarize;
use samehands_core::{Convention, Os};
use samehands_win::scancode_map::{self, Assume, Change, MapState};
use samehands_win::switch::{self, Wanted};
use samehands_win::{coexist, configio, devices, elevate, paths, setup_ops, shared_folder, task, util};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "samehands", version, about = "Your keyboard and your shortcuts on Windows (offline CLI)")]
struct Cli {
    /// Use another config root (default: %APPDATA%\samehands).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    /// Set by the process that asked for administrator rights: leave the output for it (its number).
    #[arg(long, global = true, hide = true)]
    elevated_answer: Option<String>,
    /// And the account that it runs as (a SID).
    #[arg(long, global = true, hide = true)]
    elevated_for: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum AssumeArg {
    Active,
    None,
}

#[derive(Subcommand)]
enum Cmd {
    /// Load, validate and compile the configuration; print every diagnostic.
    Check {
        #[arg(long, value_enum)]
        assume_map: Option<AssumeArg>,
        #[arg(long, value_enum, default_value = "human")]
        format: Format,
        #[arg(long)]
        deny_warnings: bool,
    },
    /// Show which row wins for a chord and what Windows receives.
    Explain {
        /// A chord in Mac notation, e.g. "cmd+c", "opt+cmd+left", "tap:ropt".
        chord: String,
        #[arg(long, conflicts_with_all = ["exe", "context"])]
        app: Option<String>,
        #[arg(long, conflicts_with = "context")]
        exe: Option<String>,
        /// With --exe: the window's class (browsers match only their main window class, e.g.
        /// Chrome_WidgetWin_1 or MozillaWindowClass; consoles are ConsoleWindowClass).
        #[arg(long, requires = "exe")]
        class: Option<String>,
        /// global | group:<id>
        #[arg(long)]
        context: Option<String>,
        #[arg(long, value_enum)]
        assume_map: Option<AssumeArg>,
        /// Also list losing candidates.
        #[arg(long)]
        all: bool,
    },
    /// Built-in data.
    Data {
        #[command(subcommand)]
        cmd: DataCmd,
    },
    /// Configuration locations.
    Config {
        #[command(subcommand)]
        cmd: ConfigCmd,
    },
    /// The below-hook Scancode Map (Left Cmd -> Right Ctrl).
    ScancodeMap {
        #[command(subcommand)]
        cmd: MapCmd,
    },
    /// First run: starter config, checks, next steps.
    Setup {
        /// Turn off Windows' Left Alt+Shift / Ctrl+Shift input-language hotkeys (journaled).
        #[arg(long)]
        disable_input_hotkeys: bool,
        /// Undo what setup changed (input-language hotkeys).
        #[arg(long)]
        undo: bool,
    },
    /// Everything `setup` leaves to do, in one go: write the keyboard map and install (asks for
    /// admin once). Restart afterwards.
    TurnOn,
    /// Stop Same Hands, keep it from starting at logon and restore the keyboard map (asks for
    /// admin). Your shortcuts and the installed files stay. Restart afterwards.
    TurnOff,
    /// Install to Program Files and register the elevated logon task (asks for admin).
    Install,
    /// Remove the task and the installed files; restore the Scancode Map (asks for admin).
    Uninstall {
        /// Also remove Same Hands' state folder in %ProgramData%.
        #[arg(long)]
        purge: bool,
    },
    /// Start the installed daemon now (runs the logon task).
    Start,
    /// Stop the running daemon (asks for admin).
    Stop,
    /// Daemon, task, map and configuration status.
    Status,
}

#[derive(Subcommand)]
enum MapCmd {
    /// Active vs desired map, state, keys waiting for a Restart.
    Status,
    /// Write the generated map (journal first). Takes effect after a Restart (not Shut down).
    Apply,
    /// Restore the original value (or delete it). Takes effect after a Restart.
    Remove {
        /// Remove the current Scancode Map even if Same Hands has no record of writing it.
        #[arg(long)]
        force: bool,
    },
}

/// The recovery scripts, embedded so `install` can lay them down next to the binaries. They
/// run without Same Hands' own binaries (see scripts/restore-keyboard.ps1).
const RESTORE_PS1: &str = include_str!("../../../scripts/restore-keyboard.ps1");
const RESTORE_CMD: &str = include_str!("../../../scripts/restore-keyboard.cmd");

pub fn main() -> i32 {
    let cli = Cli::parse();
    // `stop` first tries without admin rights (a dev-mode daemon runs unelevated).
    let stop_needs_admin = matches!(cli.cmd, Cmd::Stop)
        && !util::signal_named_event(&samehands_win::worker::shutdown_event_name())
        && coexist::process_running("samehandsd.exe");
    let needs_admin = stop_needs_admin
        || matches!(
            cli.cmd,
            Cmd::Install
                | Cmd::TurnOn
                | Cmd::TurnOff
                | Cmd::Uninstall { .. }
                | Cmd::ScancodeMap { cmd: MapCmd::Apply | MapCmd::Remove { .. } }
        );
    if matches!(cli.cmd, Cmd::Install | Cmd::TurnOn) && cfg!(debug_assertions) {
        // Refuse before asking for admin rights: a debug daemon opens a console at every logon.
        println!("This is a debug build (its daemon would open a console window at every logon).");
        println!("Build the release binaries and install from there:");
        println!("    cargo build --release");
        println!(r"    .\target\release\samehands.exe install");
        return 1;
    }
    if needs_admin && !util::is_elevated() {
        // The user's files are written without admin rights, or never.
        if matches!(cli.cmd, Cmd::TurnOn)
            && let Err(e) = configio::ensure_starter(&paths::config_root(cli.config.clone()))
        {
            eprintln!("samehands: {e}");
            return 1;
        }
        let args: Vec<String> = std::env::args().skip(1).collect();
        println!("Asking Windows for administrator rights…");
        return match elevate::run_elevated(&args) {
            Ok((code, text)) => {
                print!("{text}");
                // They belong to this account; the administrator may be another one.
                if matches!(cli.cmd, Cmd::Uninstall { .. }) {
                    give_back_hotkeys(&mut Out { buf: None });
                }
                code
            }
            Err(e) => {
                eprintln!("samehands: {e}");
                1
            }
        };
    }
    let mut out = Out { buf: cli.elevated_answer.as_ref().map(|_| String::new()) };
    let code = run(&cli, &mut out);
    if let (Some(id), Some(buf)) = (&cli.elevated_answer, &out.buf) {
        // The lines of a success say nothing new; those of a failure say why.
        if elevate::answer(id, buf).is_err() && code != 0 {
            return elevate::NO_ANSWER;
        }
    }
    code
}

fn assume(a: Option<AssumeArg>) -> Option<Assume> {
    a.map(|a| match a {
        AssumeArg::Active => Assume::Active,
        AssumeArg::None => Assume::None,
    })
}

/// Compile with host facts (optionally assuming the desired map is active).
fn load(root: &paths::ConfigRoot, assume_map: Option<Assume>, explain: bool) -> configio::Loaded {
    let advisory = coexist::advisory();
    let facts = match assume_map {
        Some(Assume::Active) => {
            let probe = configio::load_and_compile(root, &Default::default(), &advisory, 1, false, None);
            scancode_map::host_facts(Some(Assume::Active), Some(&probe.output.keyboard.desired_map))
        }
        other => scancode_map::host_facts(other, None),
    };
    configio::load_and_compile(root, &facts, &advisory, 1, explain, None)
}

fn run(cli: &Cli, out: &mut Out) -> i32 {
    let root = paths::config_root(cli.config.clone());
    match &cli.cmd {
        Cmd::Check { assume_map, format, deny_warnings } => {
            let map = assume(*assume_map);
            common::check(&root, &load(&root, map, false), || host_facts(map), *format, *deny_warnings, out)
        }
        Cmd::Explain { chord, app, exe, class, context, assume_map, all } => {
            let sel = match (app, exe) {
                (Some(a), _) => ContextSel::App(a.clone()),
                (None, Some(e)) => ContextSel::Exe(e.clone(), class.clone()),
                (None, None) => match common::context(context.as_deref()) {
                    Ok(sel) => sel,
                    Err(e) => {
                        out.line(e);
                        return 1;
                    }
                },
            };
            let map = assume(*assume_map);
            let loaded = load(&root, map, true);
            let code = common::explain(&loaded, chord, &sel, *all, &map_label(map), out);
            // An exe alone can miss apps that also match a window class (the browsers match only
            // their main window): say so instead of silently showing global.
            if let (0, ContextSel::Exe(e, None)) = (code, &sel)
                && samehands_config::explain::find_context(&loaded.output, &sel) == Ok(0)
            {
                out.line(format!(
                    "note       {e} resolved to the global context; if its app matches a window class, add --class (e.g. --class Chrome_WidgetWin_1) or use --app <id>"
                ));
            }
            code
        }
        Cmd::Data { cmd: DataCmd::Dump { dir } } => common::data_dump(dir, out),
        Cmd::Config { cmd: ConfigCmd::Path } => {
            common::config_path(&root, "samehands setup", out);
            out.line(format!("local state   {}", paths::local_machine_toml().display()));
            out.line(format!("daemon state  {}", paths::state_dir().display()));
            out.line(format!("logs          {}", paths::state_dir().join("logs").display()));
            0
        }
        Cmd::ScancodeMap { cmd } => match cmd {
            MapCmd::Status => map_status(&root, out),
            MapCmd::Apply => map_apply(&root, out),
            MapCmd::Remove { force } => {
                let loaded = load(&root, None, false);
                map_remove(&loaded.output.keyboard.desired_map, *force, out)
            }
        },
        Cmd::Setup { disable_input_hotkeys, undo } => setup(&root, *disable_input_hotkeys, *undo, out),
        Cmd::TurnOn | Cmd::Install if is_another_account(cli.elevated_for.as_deref()) => {
            // The task would start it for the administrator, not for the person at the keyboard.
            out.line("Same Hands needs an account with administrator rights.");
            out.line("If yours has them, turn off Administrator protection in Windows Security.");
            out.line("Nothing was changed.");
            1
        }
        Cmd::TurnOn => turn_on(&root, out),
        Cmd::TurnOff => stand_down(&root, out),
        Cmd::Install => install(&root, out),
        Cmd::Uninstall { purge } => {
            if cli.elevated_for.is_none() {
                give_back_hotkeys(out);
            }
            uninstall(&root, *purge, out)
        }
        Cmd::Start => match task::run() {
            Ok(()) => {
                out.line("Same Hands started (logon task).");
                0
            }
            Err(e) => {
                out.line(format!("Could not start the task ({e}). Run `samehands install` first."));
                1
            }
        },
        Cmd::Stop => {
            stop_daemon(out);
            0
        }
        Cmd::Status => status(&root, out),
    }
}

/// The state of the keyboard map that the answer is about.
fn map_label(assume_map: Option<Assume>) -> String {
    match assume_map {
        Some(Assume::Active) => "assumed active".to_string(),
        Some(Assume::None) => "assumed none".to_string(),
        None => scancode_map::status().describe().to_string(),
    }
}

fn host_facts(assume_map: Option<Assume>) -> String {
    format!(
        "map {} · lock_disabled {} · input hotkeys {} · PowerToys KBM {}",
        map_label(assume_map),
        if scancode_map::lock_disabled() { "yes" } else { "no" },
        if coexist::input_hotkeys_enabled() { "on" } else { "off" },
        if coexist::powertoys_kbm_active() { "ON (Same Hands will run in Shadow mode)" } else { "off" }
    )
}

/// The last line of `scancode-map status`. `written` = the registry holds the map of the settings,
/// `wanted` = they need one.
fn map_next(state: MapState, written: bool, wanted: bool) -> &'static str {
    match state {
        MapState::RemovalPending => "Restart to finish removing the map.",
        _ if !written => "Run `samehands scancode-map apply` (asks for admin), then Restart (not Shut down).",
        MapState::PendingReboot => "Restart (Start ▸ Power ▸ Restart, not Shut down) to activate the map.",
        _ if !wanted => "Your settings need no keyboard map.",
        _ => "The keyboard map is active.",
    }
}

fn describe_map(m: &samehands_config::ScancodeMap) -> String {
    if m.entries.is_empty() {
        return "(no entries)".into();
    }
    m.entries.iter().map(samehands_config::ScancodeMap::describe_entry).collect::<Vec<_>>().join(", ")
}

fn map_status(root: &paths::ConfigRoot, out: &mut Out) -> i32 {
    let st = scancode_map::status();
    let loaded = load(root, None, false);
    let kb = &loaded.output.keyboard;
    out.line(format!("state        {}", st.describe()));
    match &st.registry {
        Some(r) => out.line(format!("registry     {}  [{}]", r.to_hex(), describe_map(r))),
        None => out.line("registry     (no Scancode Map value)"),
    }
    match &st.active {
        Some(a) => out.line(format!("active now   {}  [{}]", a.to_hex(), describe_map(a))),
        None => out.line("active now   (none)"),
    }
    if kb.desired_map.is_empty() {
        out.line("desired      (none)");
    } else {
        out.line(format!("desired      {}  [{}]", kb.desired_map.to_hex(), describe_map(&kb.desired_map)));
    }
    if st.demoted_this_boot {
        out.line("note         the map was found inactive at runtime this boot (e.g. after Shut down with Fast Startup)");
    }
    let desired_written =
        scancode_map::is_written(&kb.desired_map, st.registry.as_ref(), st.journal.as_ref());
    if !kb.waiting.is_empty() {
        let names: Vec<&str> = kb.waiting.iter().map(|k| k.code()).collect();
        let verb = if names.len() == 1 { "keeps its" } else { "keep their" };
        out.line(format!("waiting      {} {verb} current role until the Restart", names.join(", ")));
    }
    out.line("");
    out.line(map_next(st.state, desired_written, !kb.desired_map.is_empty()));
    0
}

fn map_apply(root: &paths::ConfigRoot, out: &mut Out) -> i32 {
    let loaded = load(root, None, false);
    let kb = &loaded.output.keyboard;
    if !kb.refusals.is_empty() {
        for r in &kb.refusals {
            out.line(format!("SH9006 refused: {r}"));
        }
        return 1;
    }
    if loaded.output.config.below_hook.gate == samehands_core::config::Gate::BelowHookOff {
        out.line("below_hook = \"off\" in your configuration: nothing to apply.");
        return 1;
    }
    let st = scancode_map::status();
    let journal = st.journal.clone().unwrap_or_default();
    let merged = match scancode_map::change(&kb.desired_map, st.registry.as_ref(), Some(&journal)) {
        Ok(Change::Write(m)) => m,
        Ok(Change::Remove) => return map_remove(&kb.desired_map, true, out),
        Ok(Change::None) => {
            if kb.desired_map.is_empty() {
                out.line("Your settings need no keyboard map, and there is none of Same Hands'.");
            } else {
                out.line(format!("Already written: {}", kb.desired_map.to_hex()));
            }
            if matches!(st.state, MapState::PendingReboot | MapState::RemovalPending) {
                out.line("Restart (not Shut down) to finish.");
            }
            return 0;
        }
        Err(e) => {
            out.line(format!("refused: {e}"));
            return 1;
        }
    };
    out.line(format!("Scancode Map  {}", merged.to_hex()));
    out.line(format!("entries       {}", describe_map(&merged)));
    // Journal first (flushed), then the backup .reg, then the registry.
    // A new cycle also when the journal still records `applied` but the registry no longer holds
    // Same Hands' map (it was changed back by the restore script, the backup .reg or another
    // tool): capture what is there now as the original and rewrite the backup.
    let new_cycle = !scancode_map::applied_still_present(&journal, st.registry_raw.as_deref());
    let new_journal = scancode_map::Journal {
        original: scancode_map::original_for_apply(&journal, st.registry_raw.as_deref(), &kb.desired_map),
        applied: Some(scancode_map::hex(&merged.encode())),
        applied_at: Some(util::unix_now()),
        loaded: scancode_map::loaded_hex(st.active.as_ref()),
        removed_at: None,
        removed_map: None,
    };
    if let Err(e) = shared_folder::protect().and_then(|_| scancode_map::write_journal(&new_journal)) {
        out.line(format!("cannot write the journal: {e}"));
        return 1;
    }
    // A new apply cycle (no applied value recorded yet) writes the backup .reg so it always
    // matches the journal's original; a re-apply leaves the existing file alone.
    if new_cycle {
        let original = new_journal.original.as_deref().and_then(scancode_map::unhex);
        if let Err(e) = scancode_map::write_backup_reg(original.as_deref()) {
            out.line(format!("cannot write the backup .reg: {e}"));
            return 1;
        }
    }
    if let Err(e) = samehands_win::registry::set_binary(
        samehands_win::registry::Hive::LocalMachine,
        scancode_map::KEY_PATH,
        scancode_map::VALUE,
        &merged.encode(),
    ) {
        out.line(format!("cannot write the registry: {e}"));
        return 1;
    }
    out.line("");
    out.line("Written. Restart now (Start ▸ Power ▸ Restart — not Shut down, which may keep the old map).");
    out.line("Until then every key keeps its current behaviour.");
    out.line("");
    out.line("To undo:");
    out.line(
        "  with Same Hands:     samehands scancode-map remove   (or: samehands uninstall), then Restart",
    );
    out.line(format!(
        "  without Same Hands:  double-click {}, confirm the import, then Restart",
        paths::map_backup_path().display()
    ));
    0
}

/// Restore the original Scancode Map (or delete the value). `generated` is the map Same Hands
/// would write for the current configuration; it guards against deleting a map Same Hands did
/// not write when the journal has no record of an applied value. `force` skips that guard.
fn map_remove(generated: &samehands_config::ScancodeMap, force: bool, out: &mut Out) -> i32 {
    let st = scancode_map::status();
    let mut journal = st.journal.clone().unwrap_or_default();
    // Without a journal that records an applied value, Same Hands has no proof it wrote the
    // current map. Only touch the registry if the value is exactly the one Same Hands would
    // generate for the current configuration (same entries), unless --force is given.
    if journal.applied.is_none() && !force {
        match &st.registry {
            None => {
                out.line("There is no Scancode Map value to remove.");
                return 0;
            }
            Some(reg) if reg.same_set(generated) => {
                // Same entry set as Same Hands' generated map: safe to treat as ours.
            }
            Some(reg) => {
                out.line("Refused: the current Scancode Map is not one Same Hands recorded writing,");
                out.line("and it does not match the map Same Hands generates for your configuration.");
                out.line(format!("current   {}  [{}]", reg.to_hex(), describe_map(reg)));
                out.line(format!("generated {}  [{}]", generated.to_hex(), describe_map(generated)));
                out.line("Left untouched. To remove it anyway: samehands scancode-map remove --force");
                let backup = paths::map_backup_path();
                if backup.exists() {
                    out.line(format!("Or double-click {} and Restart.", backup.display()));
                }
                return 1;
            }
        }
    }
    // The journal records an applied map, but the registry no longer holds it: something other
    // than Same Hands changed it back (the restore script, the backup .reg, another tool). Writing
    // the journaled original now could delete or bring back a map that is not Same Hands', so
    // leave the value alone (this guard applies to uninstall and --force too).
    if journal.applied.is_some() && !scancode_map::applied_still_present(&journal, st.registry_raw.as_deref())
    {
        journal.applied = None;
        journal.applied_at = None;
        let _ = scancode_map::write_journal(&journal);
        out.line("Same Hands' map is no longer in the registry: it was changed back without Same Hands.");
        out.line("The current value was left as it is; the journal now records nothing applied.");
        return 0;
    }
    let r = match &journal.original {
        Some(orig) => match scancode_map::unhex(orig) {
            Some(bytes) => samehands_win::registry::set_binary(
                samehands_win::registry::Hive::LocalMachine,
                scancode_map::KEY_PATH,
                scancode_map::VALUE,
                &bytes,
            ),
            None => Err("the journal's original value is unreadable".into()),
        },
        None => samehands_win::registry::delete_value(
            samehands_win::registry::Hive::LocalMachine,
            scancode_map::KEY_PATH,
            scancode_map::VALUE,
        ),
    };
    if let Err(e) = r {
        out.line(format!("cannot change the registry: {e}"));
        return 1;
    }
    let waits = journal.remove(st.active.as_ref(), util::unix_now());
    let _ = scancode_map::write_journal(&journal);
    out.line(match (&journal.original, waits) {
        (Some(_), true) => "Restored the previous Scancode Map. Restart to finish.",
        (Some(_), false) => "Restored the previous Scancode Map.",
        (None, true) => {
            "Removed the Scancode Map. Restart to finish; every key is what Windows makes of it again afterwards."
        }
        (None, false) => "Removed the Scancode Map. Windows had not loaded it yet.",
    });
    0
}

fn setup(root: &paths::ConfigRoot, disable_hotkeys: bool, undo: bool, out: &mut Out) -> i32 {
    if undo {
        return match setup_ops::undo_input_hotkeys() {
            Ok(true) => {
                out.line("Restored the input-language hotkeys.");
                0
            }
            Ok(false) => {
                out.line("Nothing to undo.");
                0
            }
            Err(e) => {
                out.line(format!("undo failed: {e}"));
                1
            }
        };
    }
    out.line("samehands setup");
    out.line("");
    // 1. Keyboards.
    match devices::keyboards().iter().find(|k| k.apple) {
        Some(k) => out.line(format!("1. Keyboard: Apple keyboard over {}", k.transport)),
        None => out.line("1. Keyboard: no Apple keyboard detected"),
    }
    // 2-3. Starter config and local state.
    match configio::ensure_starter(root) {
        Ok((user, false)) => out.line(format!("2. Config: {} exists (left unchanged)", user.display())),
        Ok((user, true)) => {
            out.line(format!("2. Config: wrote the starter {} (Right Cmd = the Windows key)", user.display()))
        }
        Err(e) => {
            out.line(format!("2. Config: {e}"));
            return 1;
        }
    }
    let local = paths::local_machine_toml();
    if !local.exists() {
        let id = format!("{:016x}", util::unix_now() ^ ((std::process::id() as u64) << 32) ^ util::now_ms());
        let text = format!(
            "# %LOCALAPPDATA%\\samehands\\machine.toml -- local state, never synced (written by samehands setup)\nversion    = 1\nmachine_id = \"{id}\"\n# overlay  = \"desktop\"   # loads <config root>/machines/<overlay>.toml\n"
        );
        let _ = local.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(&local, text);
    }
    let settings = load(root, None, false).output;
    let translate = settings.habits != Os::Windows.shortcuts();
    let facts = switch::read_facts(&Wanted::new(&settings.keyboard.desired_map, translate));
    let mac = settings.habits == Convention::Mac;
    out.line(format!(
        "   For the keyboard `{}` and {} shortcuts ([profile] in that file)",
        settings.config.keyboard.id,
        if mac { "Mac" } else { "Windows" }
    ));
    if !facts.needed {
        out.line("");
        out.line("Windows does all of that by itself.");
        if facts.installed || !facts.map_written {
            out.line("Next step: samehands turn-off     (admin; Same Hands is not needed), then Restart");
        }
        return 0;
    }
    // 4. PowerToys Keyboard Manager.
    if facts.powertoys {
        out.line("3. PowerToys Keyboard Manager is ON and changes the same keys. Turn it off:");
        out.line("     PowerToys Settings ▸ Keyboard Manager ▸ Enable Keyboard Manager: Off");
        out.line("     (your remappings stay saved there).");
        if mac {
            out.line("     While it is on, Same Hands runs in Shadow mode and passes every key.");
        }
    } else {
        out.line("3. PowerToys Keyboard Manager: not in the way ✓");
    }
    // 5. Input-language hotkeys.
    if disable_hotkeys {
        match setup_ops::disable_input_hotkeys() {
            Ok(()) => out.line("4. Input-language hotkeys (Left Alt+Shift / Ctrl+Shift): turned off (undo: samehands setup --undo)"),
            Err(e) => out.line(format!("4. Input-language hotkeys: could not change them: {e}")),
        }
    } else if mac && coexist::input_hotkeys_enabled() {
        out.line("4. Input-language hotkeys (Left Alt+Shift / Ctrl+Shift) are on. Same Hands masks them;");
        out.line(
            "   to turn them off: samehands setup --disable-input-hotkeys   (Cmd+Space switches languages)",
        );
    } else {
        out.line("4. Input-language hotkeys: not in the way ✓");
    }
    // 6. VirtualBox and lock policy.
    if settings.diagnostics.iter().any(|d| d.code == "SH6014") {
        out.line(
            "5. VirtualBox's Host key is Right Ctrl, which the Cmd key will produce: pick another Host key.",
        );
    }
    if mac && scancode_map::lock_disabled() {
        out.line("5. DisableLockWorkstation is set: Ctrl+Cmd+Q (lock) may not work.");
    }
    // 7-8. Next steps.
    out.line("");
    out.line("Next steps:");
    let mut n = 1;
    if facts.powertoys {
        out.line(format!("  {n}. Turn PowerToys Keyboard Manager off (above)."));
        n += 1;
    }
    if !facts.map_written {
        out.line(format!(
            "  {n}. samehands scancode-map apply     (admin; the keyboard map, below every hook)"
        ));
        n += 1;
    }
    out.line(format!(
        "  {n}. samehands install                (admin; Program Files + logon task, starts the tray)"
    ));
    n += 1;
    if !facts.map_written || matches!(facts.map, MapState::PendingReboot | MapState::RemovalPending) {
        out.line(format!("  {n}. Restart Windows (Start ▸ Power ▸ Restart — not Shut down)"));
        n += 1;
    }
    if mac {
        out.line(format!("  {n}. Try your Mac shortcuts: copy in Notepad, switch apps, move by word"));
    }
    out.line("");
    out.line("Panic chord: both Shift keys + Esc resets the keyboard; press it again within 3 s to pause.");
    0
}

fn stop_daemon(out: &mut Out) {
    // Signal the stop event (the worker and the supervisor watch it).
    if util::signal_named_event(&samehands_win::worker::shutdown_event_name()) {
        out.line("Stop requested.");
    }
    for _ in 0..30 {
        if !coexist::process_running("samehandsd.exe") {
            out.line("Same Hands is stopped.");
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    task::end();
    out.line("Same Hands did not stop in 6 s; ended the task.");
}

fn copy_bin(name: &str, from: &Path, to: &Path, out: &mut Out) -> bool {
    let src = from.join(name);
    let dst = to.join(name);
    if src == dst {
        return true;
    }
    match std::fs::copy(&src, &dst) {
        Ok(_) => {
            out.line(format!("copied   {}", dst.display()));
            true
        }
        Err(e) => {
            out.line(format!("cannot copy {} -> {}: {e}", src.display(), dst.display()));
            false
        }
    }
}

/// What a program is called from the moment it has to go while it runs: `samehands.exe` when it removes
/// itself, or the settings app when it is open.
const OLD_PROGRAM: &str = "old.exe";

/// Was this process asked for by another account than the one it runs as?
fn is_another_account(asked: Option<&str>) -> bool {
    asked.is_some_and(|sid| util::user_sid().as_deref() != Some(sid))
}

/// The folder of this program, with the engine in it.
fn programs_here() -> Result<PathBuf, String> {
    let me = std::env::current_exe().map_err(|e| format!("cannot locate this executable: {e}"))?;
    let here = me.parent().ok_or("cannot locate this executable")?;
    if here.join("samehandsd.exe").exists() {
        Ok(here.to_path_buf())
    } else {
        Err(format!("samehandsd.exe is not next to samehands.exe in {}", here.display()))
    }
}

/// The keyboard map and the programs, or neither: a map alone would move the keys at the next start of
/// Windows, with nothing there that makes shortcuts of them.
fn turn_on(root: &paths::ConfigRoot, out: &mut Out) -> i32 {
    if let Err(e) = programs_here() {
        out.line(e);
        return 1;
    }
    let had_a_map = scancode_map::status().journal.is_some_and(|j| j.applied.is_some());
    match map_apply(root, out) {
        0 => {}
        code => return code,
    }
    let code = install(root, out);
    // Only what this run wrote. `map_apply` also succeeds without writing: another tool's map can be the one
    // that is needed.
    let wrote_one = || scancode_map::status().journal.is_some_and(|j| j.applied.is_some());
    if code != 0 && !had_a_map && wrote_one() {
        // Without its many lines: the settings app shows the last ones, which say why it failed.
        let mut quiet = Out { buf: Some(String::new()) };
        if map_remove(&samehands_config::ScancodeMap::default(), true, &mut quiet) != 0 {
            out.line("The keyboard map is still there. Remove it with `samehands turn-off`.");
        }
    }
    code
}

fn install(root: &paths::ConfigRoot, out: &mut Out) -> i32 {
    if cfg!(debug_assertions) {
        out.line("This is a debug build (its daemon would open a console window at every logon).");
        out.line("Build the release binaries and install from there:");
        out.line("    cargo build --release");
        out.line("    .\\target\\release\\samehands.exe install");
        return 1;
    }
    let dir = paths::install_dir();
    let here = match programs_here() {
        Ok(p) => p,
        Err(e) => {
            out.line(e);
            return 1;
        }
    };
    if coexist::process_running("samehandsd.exe") {
        out.line("stopping the running Same Hands…");
        stop_daemon(out);
    }
    if let Err(e) = std::fs::create_dir_all(&dir) {
        out.line(format!("cannot create {}: {e}", dir.display()));
        return 1;
    }
    if let Err(e) = shared_folder::protect().and_then(|_| shared_folder::protect_own_part()) {
        out.line(e);
        return 1;
    }
    if !copy_bin("samehandsd.exe", &here, &dir, out) || !copy_bin("samehands.exe", &here, &dir, out) {
        return 1;
    }
    // The settings app is optional here: the engine works without it.
    if here.join(paths::SETTINGS_EXE).exists() {
        // It may be the program that asked for this: a running .exe can be renamed, not replaced.
        let app = dir.join(paths::SETTINGS_EXE);
        let old = app.with_extension(OLD_PROGRAM);
        if here != dir && app.exists() {
            let _ = std::fs::remove_file(&old);
            let _ = std::fs::rename(&app, &old);
        }
        if copy_bin(paths::SETTINGS_EXE, &here, &dir, out) {
            let icon = icon_path(&dir, samehands_host::icon::ICON_FILE);
            if let Err(e) = std::fs::write(&icon, samehands_host::icon::ICON_FILE) {
                out.line(format!("cannot write {}: {e}", icon.display()));
            }
            match shortcut(&paths::start_menu_link(), &app, &icon) {
                Ok(()) => out.line(format!("menu     {}", paths::start_menu_link().display())),
                Err(e) => out.line(format!("no Start menu entry: {e}")),
            }
        }
        let _ = std::fs::remove_file(&old);
    }
    // Recovery scripts next to the binaries, so the user can go back to normal even if the
    // binaries are later removed or fail to run.
    for (name, text) in [(paths::RESTORE_PS1, RESTORE_PS1), (paths::RESTORE_CMD, RESTORE_CMD)] {
        let p = dir.join(name);
        match std::fs::write(&p, text) {
            Ok(()) => out.line(format!("copied   {}", p.display())),
            Err(e) => out.line(format!("cannot write {}: {e}", p.display())),
        }
    }
    let daemon = dir.join("samehandsd.exe");
    if let Err(e) = task::register(&daemon) {
        out.line(format!("cannot register the logon task: {e}"));
        return 1;
    }
    out.line(format!("task     {} (at logon, highest privileges)", task::TASK_NAME));
    match task::run() {
        Ok(()) => out.line("started  Same Hands (click the hand icon in the tray to open its window)"),
        Err(e) => out.line(format!("could not start the task now: {e}")),
    }
    let wanted = load(root, None, false).output.keyboard.desired_map;
    let map = scancode_map::status();
    if !scancode_map::is_written(&wanted, map.registry.as_ref(), map.journal.as_ref()) {
        out.line("");
        out.line("Run `samehands scancode-map apply`, then Restart.");
    } else if matches!(map.state, MapState::PendingReboot | MapState::RemovalPending) {
        out.line("");
        out.line(format!("The keyboard map is {}.", map.describe()));
    }
    out.line("");
    out.line(format!(
        "If anything goes wrong: double-click {} (or press both Shift keys + Esc twice to pause Same Hands).",
        paths::restore_cmd_path().display()
    ));
    0
}

/// Windows PowerShell for a command run as administrator. It gets none of the user's variables:
/// they could make it load their modules or a debugger's library.
fn admin_powershell(script: &str) -> std::process::Command {
    let system = paths::system32();
    let home = system.join(r"WindowsPowerShell\v1.0");
    let drive = system.components().next().map(|c| c.as_os_str().to_owned()).unwrap_or_default();
    let mut c = std::process::Command::new(home.join("powershell.exe"));
    c.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .env_clear()
        .env("SystemRoot", system.parent().unwrap_or(&system))
        .env("SystemDrive", drive)
        .env("PSModulePath", home.join("Modules"));
    c
}

/// Write the shortcut `link` to `app`. Windows' own script host writes the `.lnk` file.
fn shortcut(link: &Path, app: &Path, icon: &Path) -> Result<(), String> {
    let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
    let script = format!(
        "$l = (New-Object -ComObject WScript.Shell).CreateShortcut({}); $l.TargetPath = {}; \
         $l.IconLocation = {}; $l.Description = 'Your shortcuts, on every computer'; $l.Save()",
        quote(link),
        quote(app),
        quote(icon)
    );
    let r = admin_powershell(&script).output().map_err(|e| e.to_string())?;
    if r.status.success() && link.exists() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&r.stderr).trim().to_string())
    }
}

/// Where the icon of the Start menu entry goes. Windows goes on showing the picture that it once read from
/// a path, so another picture gets another path. The files of earlier versions stay until `uninstall`:
/// a copy of the entry on the desktop still shows them.
fn icon_path(dir: &Path, picture: &[u8]) -> PathBuf {
    let mut hasher = std::hash::DefaultHasher::new();
    picture.hash(&mut hasher);
    dir.join(format!("samehands-{:016x}.ico", hasher.finish()))
}

/// Remove what this and earlier versions left in `dir` besides the programs.
fn remove_leftovers(dir: &Path) {
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten().map(|f| f.path()) {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if name.ends_with(&format!(".{OLD_PROGRAM}")) || name.ends_with(".ico") {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Stop the engine for good: end it, unregister the logon task, restore the keyboard map.
fn stand_down(root: &paths::ConfigRoot, out: &mut Out) -> i32 {
    if coexist::process_running("samehandsd.exe") {
        stop_daemon(out);
    }
    let mut code = 0;
    match task::unregister() {
        Ok(()) => out.line(format!("removed  task {}", task::TASK_NAME)),
        Err(e) => {
            out.line(format!("task: {e}"));
            code = 1;
        }
    }
    let st = scancode_map::status();
    if st.journal.as_ref().is_some_and(|j| j.applied.is_some()) {
        // The journal records an applied map, so Same Hands wrote it: remove without the guard.
        code |= map_remove(&samehands_config::ScancodeMap::default(), true, out);
    } else if let Some(reg) = &st.registry {
        // No record (the journal was lost), but it may still be exactly the map Same Hands writes.
        let desired = load(root, None, false).output.keyboard.desired_map;
        if reg.same_set(&desired) {
            code |= map_remove(&desired, false, out);
        }
    }
    code
}

/// Windows' hotkeys for the input language, if `setup --disable-input-hotkeys` turned them off.
fn give_back_hotkeys(out: &mut Out) {
    match setup_ops::undo_input_hotkeys() {
        Ok(true) => out.line("restored the input-language hotkeys"),
        Ok(false) => {}
        Err(e) => out.line(format!("cannot restore the input-language hotkeys: {e}")),
    }
}

/// Delete a program. While it runs (this one does), it cannot be deleted, but it can be renamed, and Windows
/// deletes it at the restart. Not under its own name: a new one may be installed before the restart.
fn remove_program(p: &Path) -> Result<&'static str, String> {
    let Err(e) = std::fs::remove_file(p) else { return Ok("") };
    let old = p.with_extension(OLD_PROGRAM);
    let _ = std::fs::remove_file(&old);
    match std::fs::rename(p, &old) {
        Ok(()) if util::delete_at_restart(&old) => Ok(" (gone after the restart)"),
        _ => Err(e.to_string()),
    }
}

fn uninstall(root: &paths::ConfigRoot, purge: bool, out: &mut Out) -> i32 {
    let code = stand_down(root, out);
    let link = paths::start_menu_link();
    if link.exists() && std::fs::remove_file(&link).is_ok() {
        out.line(format!("removed  {}", link.display()));
    }
    let dir = paths::install_dir();
    for name in ["samehandsd.exe", "samehands.exe", paths::SETTINGS_EXE] {
        let p = dir.join(name);
        if p.exists() {
            match remove_program(&p) {
                Ok(when) => out.line(format!("removed  {}{when}", p.display())),
                Err(e) => out.line(format!("cannot remove {}: {e}", p.display())),
            }
        }
    }
    if code != 0 {
        out.line(format!(
            "Not everything could be undone, so {} stays: double-click it to put the keyboard back.",
            paths::restore_cmd_path().display()
        ));
    }
    for name in [paths::RESTORE_PS1, paths::RESTORE_CMD] {
        let p = dir.join(name);
        if code == 0 && p.exists() {
            match std::fs::remove_file(&p) {
                Ok(()) => out.line(format!("removed  {}", p.display())),
                Err(e) => out.line(format!("cannot remove {}: {e}", p.display())),
            }
        }
    }
    remove_leftovers(&dir);
    if std::fs::remove_dir(&dir).is_err() {
        // At the restart, after what is still in it. It stays if something new is in it by then.
        util::delete_at_restart(&dir);
    }
    if purge {
        let s = paths::state_dir();
        if std::fs::remove_dir_all(&s).is_ok() {
            out.line(format!("removed  {}", s.display()));
        }
    }
    out.line("Your configuration in %APPDATA%\\samehands was kept.");
    code
}

fn status(root: &paths::ConfigRoot, out: &mut Out) -> i32 {
    let running = coexist::process_running("samehandsd.exe");
    out.line(format!("daemon       {}", if running { "running" } else { "not running" }));
    out.line(format!("logon task   {}", task::query().unwrap_or_else(|| "not installed".into())));
    let st = scancode_map::status();
    out.line(format!("keyboard map {}", st.describe()));
    let backup = paths::map_backup_path();
    if backup.exists() {
        out.line(format!("map backup   {}", backup.display()));
    } else {
        out.line("map backup   (none; written by `samehands scancode-map apply`)");
    }
    let restore = paths::restore_cmd_path();
    out.line(format!(
        "restore tool {}",
        if restore.exists() {
            restore.display().to_string()
        } else {
            "not installed (run `samehands install`)".to_string()
        }
    ));
    out.line(format!(
        "PowerToys    Keyboard Manager {}",
        if coexist::powertoys_kbm_active() { "ON (Same Hands runs in Shadow mode)" } else { "off" }
    ));
    let loaded = load(root, None, false);
    let diags: Vec<samehands_config::Diag> = loaded.all_diags().cloned().collect();
    let sum = summarize(&diags);
    out.line(format!(
        "config       {} · {} errors, {} warnings",
        root.path.join("samehands.toml").display(),
        sum.errors,
        sum.warnings
    ));
    if let Some(e) = loaded.first_config_error() {
        out.line(format!("first error  {e}"));
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `New-Object` comes from a module, and a planted one of the user's would run as administrator.
    #[test]
    fn the_admin_shell_knows_only_windows_own_modules() {
        let show = "$env:PSModulePath; (Get-Command New-Object).Source; \"[$env:USERPROFILE$env:PATH]\"";
        let r = admin_powershell(show).output().unwrap();
        let text = String::from_utf8_lossy(&r.stdout).to_lowercase();
        assert!(r.status.success() && text.contains("microsoft.powershell.utility"), "{text}");
        let lines: Vec<&str> = text.lines().map(str::trim).collect();
        let known = |d: &str| d.contains(r"\windows\system32\") || d.contains(r"\program files\");
        assert!(lines[0].split(';').all(known), "{text}");
        assert!(!text.contains(r"\users\"), "{text}");
    }

    #[test]
    fn the_start_menu_entry_opens_the_app_and_has_its_icon() {
        let dir = std::env::temp_dir().join(format!("Same Hands' entry {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (link, app, icon) = (dir.join("k.lnk"), dir.join("app.exe"), dir.join("k.ico"));
        shortcut(&link, &app, &icon).unwrap();
        let show = format!(
            "$l = (New-Object -ComObject WScript.Shell).CreateShortcut('{}'); $l.TargetPath; $l.IconLocation",
            link.display().to_string().replace('\'', "''")
        );
        let r = admin_powershell(&show).output().unwrap();
        let text = String::from_utf8_lossy(&r.stdout).into_owned();
        std::fs::remove_dir_all(&dir).unwrap();
        let expected = [app.display().to_string(), format!("{},0", icon.display())];
        assert_eq!(text.lines().collect::<Vec<_>>(), expected);
        // Windows keeps a cache there, in a folder of that very name when the variable is missing.
        assert!(!std::path::Path::new("%SystemDrive%").exists());
    }

    #[test]
    fn another_picture_gets_another_path() {
        let dir = Path::new(r"C:\x");
        let path = icon_path(dir, b"one");
        assert_eq!(path, icon_path(dir, b"one"));
        assert_ne!(path, icon_path(dir, b"two"));
        assert_eq!((path.parent(), path.extension()), (Some(dir), Some("ico".as_ref())));
    }

    #[test]
    fn what_earlier_versions_left_can_be_removed() {
        let dir = std::env::temp_dir().join(format!("samehands-leftovers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let icons = [dir.join("samehands.ico"), icon_path(&dir, b"one"), icon_path(&dir, b"two")];
        let old = [dir.join("samehands.old.exe"), dir.join("samehands-settings.old.exe")];
        let other = dir.join("notes.txt");
        icons.iter().chain(&old).chain([&other]).for_each(|p| std::fs::write(p, "x").unwrap());
        remove_leftovers(&dir);
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, [other]);
    }

    #[test]
    fn a_program_that_runs_gets_out_of_the_way() {
        let dir = std::env::temp_dir().join(format!("samehands-remove-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (idle, busy) = (dir.join("a.exe"), dir.join("b.exe"));
        std::fs::write(&idle, "x").unwrap();
        assert_eq!(remove_program(&idle), Ok(""));
        std::fs::copy(paths::system32().join("ping.exe"), &busy).unwrap();
        let quiet = std::process::Stdio::null;
        let mut run = std::process::Command::new(&busy);
        let mut run = run.args(["-n", "60", "127.0.0.1"]).stdout(quiet()).spawn().unwrap();
        let r = remove_program(&busy);
        // Only an administrator may ask Windows to delete something at the restart.
        assert_eq!(r.is_ok(), util::is_elevated(), "{r:?}");
        assert!(!busy.exists() && dir.join("b.old.exe").exists(), "a new one can be installed now");
        run.kill().unwrap();
        run.wait().unwrap();
        remove_leftovers(&dir);
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn the_map_status_ends_with_what_to_do_next() {
        let apply = "Run `samehands scancode-map apply`";
        for state in [MapState::NotInstalled, MapState::PendingReboot, MapState::Active] {
            assert!(map_next(state, false, true).starts_with(apply), "{state:?}");
        }
        assert!(map_next(MapState::Active, false, false).starts_with(apply), "ours has to go");
        assert!(map_next(MapState::PendingReboot, true, true).starts_with("Restart"));
        assert!(map_next(MapState::RemovalPending, true, false).starts_with("Restart"));
        assert!(map_next(MapState::RemovalPending, false, true).starts_with("Restart"), "turned off");
        assert_eq!(map_next(MapState::Active, true, true), "The keyboard map is active.");
        // No map, or one from before Same Hands.
        for state in [MapState::NotInstalled, MapState::Active] {
            assert_eq!(map_next(state, true, false), "Your settings need no keyboard map.");
        }
    }

    #[test]
    fn the_switch_commands_parse_as_the_settings_app_sends_them() {
        let cmd = |a: &[&str]| Cli::try_parse_from([&["samehands"], a].concat());
        let on = cmd(&["turn-on", "--elevated-answer", "12-34", "--elevated-for", "S-1-5-21-1"]).unwrap();
        assert!(matches!(on.cmd, Cmd::TurnOn) && on.elevated_answer.is_some());
        assert!(is_another_account(on.elevated_for.as_deref()), "nobody here has this SID");
        assert!(!is_another_account(util::user_sid().as_deref()) && !is_another_account(None));
        let off = cmd(&["turn-off", "--config", r"D:\cfg"]).unwrap();
        assert!(matches!(off.cmd, Cmd::TurnOff) && off.config.is_some());
    }
}
