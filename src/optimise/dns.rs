//! Empties the DNS cache with `ipconfig`. Only the exit code counts: the text is in the language
//! of Windows.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::approve::Place;
use crate::approve::launch::{hide_console, system_root};
use crate::apps::write_down;

const STAND_IN: &str = "stand-ins/flush-dns.txt";
const PROGRAM: &str = r"System32\ipconfig.exe";
const ARGUMENT: &str = "/flushdns";

/// An error is a sentence for a person.
pub(crate) fn flush(place: &Place) -> Result<(), String> {
    match place {
        Place::Pc => run_ipconfig(),
        Place::TestHome(home) => stand_in(home),
        Place::MovedState => Err("CCLEAN_HOME is set, so nothing runs here.".to_owned()),
    }
}

fn run_ipconfig() -> Result<(), String> {
    let cannot = |err| format!("Windows could not be asked to empty the DNS cache: {err}");
    let mut command = Command::new(system_root().map_err(cannot)?.join(PROGRAM));
    command
        .arg(ARGUMENT)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut command);
    let status = command.status().map_err(cannot)?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "Windows did not empty the DNS cache: ipconfig ended with {status}."
        ))
    }
}

/// The command is written down, and `stand-ins/flush-dns.txt` with another text than `done` makes
/// it fail.
fn stand_in(home: &Path) -> Result<(), String> {
    write_down(&format!("{PROGRAM} {ARGUMENT}"), home)
        .map_err(|err| format!("stand-ins/started.txt: {err}"))?;
    match fs::read_to_string(home.join(STAND_IN)) {
        Ok(text) if text.trim() == "done" => Ok(()),
        Ok(text) => Err(format!(
            "Windows did not empty the DNS cache: {STAND_IN} says \"{}\".",
            text.trim()
        )),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("{STAND_IN}: {err}")),
    }
}
