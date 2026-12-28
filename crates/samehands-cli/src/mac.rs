//! The commands on a Mac.

use crate::common::{self, ConfigCmd, DataCmd, Format, Out};
use clap::{Parser, Subcommand};
use samehands_config::explain::ContextSel;
use samehands_config::{AdvisoryFacts, HostFacts, builtin};
use samehands_core::Os;
use samehands_host::configio::{self, ConfigRoot, Loaded};
use samehands_host::switch::{Power, Wanted, translates};
use samehands_mac::{paths, setup};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "samehands", version, about = "Your keyboard and your shortcuts on a Mac (offline CLI)")]
struct Cli {
    /// Use another config root (default: ~/Library/Application Support/samehands).
    #[arg(long, global = true)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Load, validate and compile the configuration; print every diagnostic.
    Check {
        #[arg(long, value_enum, default_value = "human")]
        format: Format,
        #[arg(long)]
        deny_warnings: bool,
    },
    /// Show which row wins for a chord and what the Mac receives.
    Explain {
        /// A chord in the notation of your shortcuts, e.g. "ctrl+c", "win+left", "alt+f4".
        chord: String,
        #[arg(long, conflicts_with_all = ["bundle", "context"])]
        app: Option<String>,
        /// The bundle of the app, e.g. com.apple.Terminal.
        #[arg(long, conflicts_with = "context")]
        bundle: Option<String>,
        /// global | group:<id>
        #[arg(long)]
        context: Option<String>,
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
    /// Run Same Hands now and whenever you log in. The Mac has to allow it, under Privacy & Security.
    TurnOn,
    /// Stop Same Hands and keep it from starting again. Your shortcuts and the program stay.
    TurnOff,
    /// Start the engine, or start it again.
    Start,
    /// Stop the engine until you log in again.
    Stop,
    /// Whether it works, and what is missing.
    Status,
}

fn load(root: &ConfigRoot, explain: bool) -> Loaded {
    let (facts, advisory) = (HostFacts::on(Os::Macos), AdvisoryFacts::default());
    configio::load_and_compile(root, configio::read_plain, &facts, &advisory, 1, explain, None)
}

pub fn main() -> i32 {
    let cli = Cli::parse();
    let root = paths::config_root(cli.config);
    let out = &mut Out::default();
    let done = |r: Result<(), String>, text: &str, out: &mut Out| match r {
        Ok(()) => {
            out.line(text);
            0
        }
        Err(e) => {
            eprintln!("samehands: {e}");
            1
        }
    };
    match cli.cmd {
        Cmd::Check { format, deny_warnings } => {
            let facts = || setup::computer().0;
            common::check(&root, &load(&root, false), facts, format, deny_warnings, out)
        }
        Cmd::Explain { chord, app, bundle, context, all } => {
            let sel = match (app, bundle) {
                (Some(a), _) => Ok(ContextSel::App(a)),
                (None, Some(c)) => Ok(ContextSel::Exe(String::new(), Some(c))),
                (None, None) => common::context(context.as_deref()),
            };
            match sel {
                Ok(sel) => common::explain(&load(&root, true), &chord, &sel, all, "in the program", out),
                Err(e) => {
                    out.line(e);
                    1
                }
            }
        }
        Cmd::Data { cmd: DataCmd::Dump { dir } } => common::data_dump(&dir, out),
        Cmd::Config { cmd: ConfigCmd::Path } => {
            common::config_path(&root, "samehands turn-on", out);
            out.line(format!("local state   {}", paths::state_dir().display()));
            out.line(format!("log           {}", paths::log().display()));
            0
        }
        Cmd::TurnOn => {
            let starter = configio::ensure_starter(&root, builtin::starter(Os::Macos)).map(drop);
            match starter.and_then(|()| setup::turn_on()) {
                Ok(()) => status(&root, out),
                r => done(r, "", out),
            }
        }
        Cmd::TurnOff => done(setup::turn_off(), "Same Hands is off.", out),
        Cmd::Start => done(setup::start(), "The engine started.", out),
        Cmd::Stop => done(setup::stop(), "The engine stopped.", out),
        Cmd::Status => status(&root, out),
    }
}

/// How it is, in one line, and what the user has to do.
fn words(power: Power) -> &'static str {
    match power {
        Power::On => "on",
        Power::Off | Power::OffAfterRestart => "off (samehands turn-on)",
        Power::NotNeeded => "off, and your settings do not need it",
        Power::Paused => "paused (both Shift keys and Esc, twice, resume)",
        Power::NotRunning => "not running (samehands start)",
        Power::Steps { .. } => "not allowed yet: System Settings > Privacy & Security > Accessibility",
    }
}

fn status(root: &ConfigRoot, out: &mut Out) -> i32 {
    let loaded = load(root, false);
    let settings = &loaded.output;
    let wanted = Wanted::new(&settings.keyboard.desired_map, translates(settings.habits, Os::Macos));
    let facts = setup::read_facts(&wanted);
    out.line(format!("Same Hands   {}", words(setup::power(&facts))));
    let engine = match &facts.engine {
        None => "not running".to_string(),
        Some((mode, why)) if why.is_empty() => mode.name().to_string(),
        Some((mode, why)) => format!("{} ({why})", mode.name()),
    };
    out.line(format!("engine       {engine}{}", if facts.enabled { ", starts when you log in" } else { "" }));
    let (name, note) = setup::computer();
    out.line(format!("system       {name} ({note})"));
    let sum = samehands_config::summarize(&loaded.all_diags().cloned().collect::<Vec<_>>());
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
    use clap::CommandFactory;

    #[test]
    fn the_commands_are_well_formed() {
        Cli::command().debug_assert();
        let explain =
            Cli::try_parse_from(["samehands", "explain", "ctrl+c", "--bundle", "com.apple.Terminal"]);
        assert!(matches!(explain.unwrap().cmd, Cmd::Explain { bundle: Some(_), .. }));
        assert!(
            Cli::try_parse_from(["samehands", "explain", "ctrl+c", "--app", "a", "--bundle", "b"]).is_err()
        );
    }
}
