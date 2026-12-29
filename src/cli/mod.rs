pub(crate) mod action;
mod answer;
pub(crate) mod apply;
mod apps;
mod ask;
pub(crate) mod check;
mod choose;
pub(crate) mod debloat;
mod elevated;
pub(crate) mod explore;
mod history;
mod layout;
mod list;
pub mod memory;
pub(crate) mod optimise;
pub(crate) mod output;
mod plan;
mod progress;
mod prompt;
pub(crate) mod report;
pub(crate) mod selection;
pub(crate) mod session;
mod startup;
pub(crate) mod status;
pub(crate) mod style;
mod undo;
pub(crate) mod wrap;

use std::ffi::{OsStr, OsString};
use std::io::{self, Write};
use std::process::ExitCode;

use cclean::{ApplyError, StateError};
use clap::{CommandFactory, Parser, Subcommand};
use serde::Serialize;

/// Finds and clears the files that fill a Windows drive.
#[derive(Debug, Parser)]
#[command(name = "cclean", version)]
pub struct Cli {
    /// Print one JSON document on stdout
    #[arg(long, global = true)]
    pub json: bool,

    /// List the paths behind each line of text output
    #[arg(id = "show-paths", long = "paths", global = true)]
    pub paths: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Look at everything, or at the named targets, and change nothing
    Check(check::CheckArgs),
    /// Do all free cleaning
    Run,
    /// Clean the named targets, or all that is free
    Clean(action::CleanArgs),
    /// Save what an action would do and change nothing
    Plan(plan::PlanArgs),
    /// Do what a saved plan says
    Apply(apply::ApplyArgs),
    /// Ask again about a plan that waits for a yes
    Answer(answer::AnswerArgs),
    /// What the yes window runs; it needs the ticket that only cclean gives it
    #[command(hide = true)]
    Ask(ask::AskArgs),
    /// What the copy of cclean with admin rights runs
    #[command(hide = true)]
    Elevated(elevated::ElevatedArgs),
    /// Show what earlier runs did and what waits for a yes
    History(history::HistoryArgs),
    /// List the targets without looking for files
    List,
    /// List the installed apps that may be removed, or remove the named ones
    Apps(apps::AppsArgs),
    /// List the Windows extras that can go off, or turn the named ones off
    Debloat(debloat::DebloatArgs),
    /// List what starts at sign-in, or turn the named entries off or on
    Startup(startup::StartupArgs),
    /// List which programs use the memory, or close the named ones
    Memory(memory::MemoryArgs),
    /// List what is in a folder by size, the biggest first
    Explore(explore::ExploreArgs),
    /// Say how the PC is doing and which command helps
    Status,
    /// Empty the DNS, icon and thumbnail caches
    Optimise(optimise::OptimiseArgs),
    /// Put back the Windows settings that a run changed
    Undo(undo::UndoArgs),
}

#[derive(Debug)]
pub enum CliError {
    Usage(String),
    Failed(String),
    /// A plan waits for the owner's yes. The report was already printed on stdout; exit 3.
    /// Holds the line that says so on stderr.
    Asked(String),
    /// The report was already printed on stdout; exit 1. Holds the line that says why on stderr,
    /// empty when that was said already or a person reads the report.
    ReportedFailure(String),
}

impl CliError {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Failed(_) | Self::ReportedFailure(_) => 1,
            Self::Asked(_) => 3,
        }
    }

    fn code(&self) -> &'static str {
        match self {
            Self::Usage(_) => "usage",
            Self::Failed(_) | Self::ReportedFailure(_) => "failed",
            Self::Asked(_) => "asked",
        }
    }

    pub fn message(&self) -> &str {
        match self {
            Self::Usage(message)
            | Self::Failed(message)
            | Self::Asked(message)
            | Self::ReportedFailure(message) => message,
        }
    }
}

impl From<StateError> for CliError {
    fn from(err: StateError) -> Self {
        match err {
            // An unknown plan or run: the same call fails again.
            StateError::NotFound { .. } => Self::Usage(err.to_string()),
            _ => Self::Failed(err.to_string()),
        }
    }
}

impl From<ApplyError> for CliError {
    fn from(err: ApplyError) -> Self {
        match err {
            ApplyError::State(err) => err.into(),
            ApplyError::AlreadyUsed { .. }
            | ApplyError::TooOld { .. }
            | ApplyError::Declined { .. }
            | ApplyError::NotAsShown { .. }
            | ApplyError::NotAnUndo { .. } => Self::Usage(err.to_string()),
            ApplyError::Busy { .. } => Self::Failed(err.to_string()),
            // Only a plan that changed since it was read gets here.
            ApplyError::NeedsYes { ref plan, .. } => {
                Self::Failed(format!("{err}; run `cclean answer {plan}`"))
            }
        }
    }
}

#[derive(Serialize)]
struct ErrorDoc<'a> {
    error: ErrorBody<'a>,
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    code: &'a str,
    message: &'a str,
}

/// True when `--json` appears before a `--` separator.
pub fn json_requested(args: &[impl AsRef<OsStr>]) -> bool {
    args.iter()
        .skip(1)
        .map(|arg| arg.as_ref())
        .take_while(|arg| *arg != OsStr::new("--"))
        .any(|arg| arg == OsStr::new("--json"))
}

pub fn dispatch(cli: &Cli, command: &Command) -> Result<(), CliError> {
    match *command {
        Command::Check(ref args) => check::run(args, cli.json, cli.paths),
        Command::Run => action::run(&action::CleanArgs::default(), cli.json, cli.paths),
        Command::Clean(ref args) => action::run(args, cli.json, cli.paths),
        Command::Plan(ref args) => plan::run(args, cli.json, cli.paths),
        Command::Apply(ref args) => apply::run(args, cli.json, cli.paths),
        Command::Answer(ref args) => answer::run(args, cli.json, cli.paths),
        Command::Ask(ref args) => ask::run(args, cli.json, cli.paths),
        Command::Elevated(ref args) => elevated::run(args),
        Command::History(ref args) => history::run(args, cli.json, cli.paths),
        Command::List => list::run(cli.json),
        Command::Apps(ref args) => apps::run(args, cli.json, cli.paths),
        Command::Debloat(ref args) => debloat::run(args, cli.json, cli.paths),
        Command::Startup(ref args) => startup::run(args, cli.json, cli.paths),
        Command::Memory(ref args) => memory::run(args, cli.json, cli.paths),
        Command::Explore(ref args) => explore::run(args, cli.json, cli.paths),
        Command::Status => status::run(cli.json),
        Command::Optimise(ref args) => optimise::run(args, cli.json, cli.paths),
        Command::Undo(ref args) => undo::run(args, cli.json, cli.paths),
    }
}

/// No command and no app: the help on stderr, or with `--json` a usage error.
pub fn no_command(args: &[OsString], json: bool) -> ExitCode {
    if json {
        let message = "no command was given; see `cclean --help`".to_owned();
        return print_error(&CliError::Usage(message), true);
    }
    // Only the program name, so that clap shows its help, whatever flags came with it.
    let help = Cli::command()
        .arg_required_else_help(true)
        .try_get_matches_from(args.iter().take(1));
    if let Err(err) = help {
        let _ = err.print();
    }
    ExitCode::from(2)
}

/// Handle a clap parse error: help and version exit 0, usage errors exit 2.
pub fn handle_parse_error(err: clap::Error, json_requested: bool) -> ExitCode {
    if err.exit_code() == 0 {
        let _ = err.print();
        return ExitCode::SUCCESS;
    }
    let message = first_line_message(&err);
    if json_requested {
        return print_error(&CliError::Usage(message), true);
    }
    let _ = err.print();
    ExitCode::from(err.exit_code() as u8)
}

pub fn print_error(err: &CliError, json: bool) -> ExitCode {
    if let CliError::Asked(line) | CliError::ReportedFailure(line) = err {
        if !line.is_empty() {
            let _ = writeln!(io::stderr().lock(), "{line}");
        }
        return ExitCode::from(err.exit_code());
    }
    if json {
        let doc = ErrorDoc {
            error: ErrorBody {
                code: err.code(),
                message: err.message(),
            },
        };
        match serde_json::to_string(&doc) {
            Ok(text) => {
                let _ = writeln!(io::stdout().lock(), "{text}");
            }
            Err(_) => {
                let _ = writeln!(
                    io::stdout().lock(),
                    "{{\"error\":{{\"code\":\"failed\",\"message\":\"could not render error\"}}}}"
                );
            }
        }
    } else {
        let _ = writeln!(io::stderr().lock(), "error: {}", err.message());
    }
    ExitCode::from(err.exit_code())
}

fn first_line_message(err: &clap::Error) -> String {
    let rendered = err.to_string();
    let first = rendered.lines().next().unwrap_or("").trim();
    first.strip_prefix("error: ").unwrap_or(first).to_owned()
}
