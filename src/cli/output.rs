use std::io::{self, Write};

use serde::Serialize;

use super::CliError;

/// The one JSON document of a command.
pub fn json(value: &impl Serialize) -> Result<(), CliError> {
    let text = serde_json::to_string(value)
        .map_err(|err| CliError::Failed(format!("could not render JSON: {err}")))?;
    line(&text)
}

pub fn line(text: &str) -> Result<(), CliError> {
    writeln!(io::stdout().lock(), "{text}").map_err(write_error)
}

pub fn write_error(err: io::Error) -> CliError {
    CliError::Failed(format!("could not write output: {err}"))
}

pub fn human_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut value = bytes as f64 / 1024.0;
    let mut unit = units[0];
    for next in &units[1..] {
        if value < 1024.0 {
            break;
        }
        value /= 1024.0;
        unit = next;
    }
    format!("{value:.1} {unit}")
}
