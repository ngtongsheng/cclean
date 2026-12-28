pub mod big;
pub mod clean;
pub mod models;
pub mod scan;

use std::ffi::OsStr;
use std::io::{self, Write};
use std::process::ExitCode;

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
    /// Measure every cleanup category without deleting anything
    Scan,
    /// List files at or above a size threshold without deleting anything
    Big(big::BigArgs),
    /// Plan cleanup, or delete with --apply
    Clean(clean::CleanArgs),
    /// List AI model files, or plan and delete them
    Models(models::ModelsArgs),
}

#[derive(Debug)]
pub enum CliError {
    Usage(String),
    Failed(String),
    /// The report was already printed on stdout; exit 1 without error output.
    ReportedFailure,
}

impl CliError {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => 2,
            Self::Failed(_) | Self::ReportedFailure => 1,
        }
    }

    fn code(&self) -> &'static str {
        match self {
            Self::Usage(_) => "usage",
            Self::Failed(_) | Self::ReportedFailure => "failed",
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Usage(message) | Self::Failed(message) => message,
            Self::ReportedFailure => "",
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
        Command::Scan => scan::run(cli.json),
        Command::Big(ref args) => big::run(args, cli.json),
        Command::Clean(ref args) => clean::run(args, cli.json),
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
