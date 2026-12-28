mod action;
mod apply;
mod big;
mod check;
mod history;
mod list;
mod models;
mod output;
mod plan;
mod prompt;
mod report;
mod selection;
mod session;

use std::ffi::OsStr;
use std::io::{self, Write};
use std::process::ExitCode;

use cclean::{ApplyError, StateError};
use clap::{Parser, Subcommand};
use serde::Serialize;

/// Finds and clears the files that fill a Windows drive.
#[derive(Debug, Parser)]
#[command(name = "cclean", version, arg_required_else_help = true)]
pub struct Cli {
    /// Print one JSON document on stdout
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Look at everything and change nothing
    Check,
    /// Do all free cleaning
    Run,
    /// Clean the named targets, or all that is free
    Clean(action::CleanArgs),
    /// Save what an action would do and change nothing
    Plan(plan::PlanArgs),
    /// Do what a saved plan says
    Apply(apply::ApplyArgs),
    /// Show what earlier runs did
    History(history::HistoryArgs),
    /// List the targets without looking for files
    List,
    /// List files at or above a size threshold without deleting anything
    Big(big::BigArgs),
    /// List AI model files, or plan and delete them
    Models(models::ModelsArgs),
}

#[derive(Debug)]
pub enum CliError {
    Usage(String),
    Failed(String),
    /// Something that needs a person's yes was asked for without one.
    NeedsYes(String),
    /// The report was already printed on stdout; exit 1 without error output.
    ReportedFailure,
}

impl CliError {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Failed(_) | Self::ReportedFailure => 1,
            Self::NeedsYes(_) => 3,
        }
    }

    fn code(&self) -> &'static str {
        match self {
            Self::Usage(_) => "usage",
            Self::Failed(_) | Self::ReportedFailure => "failed",
            Self::NeedsYes(_) => "needs-yes",
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Usage(message) | Self::Failed(message) | Self::NeedsYes(message) => message,
            Self::ReportedFailure => "",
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
            ApplyError::AlreadyUsed { .. } | ApplyError::TooOld { .. } => {
                Self::Usage(err.to_string())
            }
            ApplyError::Busy { .. } => Self::Failed(err.to_string()),
            ApplyError::NeedsYes { ref plan, .. } => Self::NeedsYes(format!(
                "{err}; run `cclean apply {plan}` in a terminal without --json"
            )),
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

pub fn dispatch(cli: &Cli) -> Result<(), CliError> {
    match cli.command {
        Command::Check => check::run(cli.json),
        Command::Run => action::run(&[], cli.json),
        Command::Clean(ref args) => action::run(&args.targets, cli.json),
        Command::Plan(ref args) => plan::run(args, cli.json),
        Command::Apply(ref args) => apply::run(args, cli.json),
        Command::History(ref args) => history::run(args, cli.json),
        Command::List => list::run(cli.json),
        Command::Big(ref args) => big::run(args, cli.json),
        Command::Models(ref args) => models::run(args, cli.json),
    }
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
    if matches!(err, CliError::ReportedFailure) {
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
