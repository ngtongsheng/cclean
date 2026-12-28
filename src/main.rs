mod cli;

use std::ffi::OsString;
use std::process::ExitCode;

use clap::Parser;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().collect();
    let json_requested = cli::json_requested(&args);
    let parsed = match cli::Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(err) => return cli::handle_parse_error(err, json_requested),
    };
    match cli::dispatch(&parsed) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => cli::print_error(&err, parsed.json),
    }
}
