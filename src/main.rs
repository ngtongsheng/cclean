mod cli;
mod tui;

use std::ffi::OsString;
use std::io::{self, IsTerminal};
use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().collect();
    let json_requested = cli::json_requested(&args);
    let parsed = match cli::Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(err) => return cli::handle_parse_error(err, json_requested),
    };
    let result = match &parsed.command {
        Some(command) => cli::dispatch(&parsed, command),
        None if tui::opens_app(
            io::stdin().is_terminal(),
            io::stdout().is_terminal(),
            parsed.json,
        ) =>
        {
            tui::run()
        }
        None => return cli::no_command(&args, parsed.json),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => cli::print_error(&err, parsed.json),
    }
}
