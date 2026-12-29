//! Asks a program to close and looks whether it did. A program is never ended by force: `taskkill`
//! sends the close message of Windows, and a program can answer it with a question. WSL is the
//! exception: `wsl --shutdown` stops it, with all that runs in it.

use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::processes::{Process, processes, stand_in};
use crate::approve::Place;
use crate::approve::launch::{hide_console, system_root};
use crate::apps::write_down;

const TASKKILL: &str = r"System32\taskkill.exe";
const WSL_PROGRAM: &str = r"System32\wsl.exe";
const FOR_A_PROGRAM: Duration = Duration::from_secs(30);
const FOR_WSL: Duration = Duration::from_secs(60);
const BETWEEN_LOOKS: Duration = Duration::from_millis(250);

/// Asks these processes, all of one program, to close. Returns those that still run when the time is
/// over. An error is a sentence for a person.
pub(crate) fn close(program: &[Process], place: &Place) -> Result<Vec<Process>, String> {
    let is_wsl = program.iter().any(Process::is_wsl);
    let (tool, arguments, limit) = if is_wsl {
        (WSL_PROGRAM, vec!["--shutdown".to_owned()], FOR_WSL)
    } else {
        (TASKKILL, close_message(program), FOR_A_PROGRAM)
    };
    match place {
        Place::Pc => {
            start(tool, &arguments)?;
            still_running(program, limit)
        }
        Place::TestHome(home) => {
            write_down(&format!("{tool} {}", arguments.join(" ")), home)
                .map_err(|err| format!("stand-ins/started.txt: {err}"))?;
            let stays = stand_in(home).map_err(|err| err.to_string())?;
            let does_stay = |process: &&Process| {
                stays
                    .iter()
                    .any(|(known, stays)| *stays && known.is_same(process))
            };
            Ok(program.iter().filter(does_stay).cloned().collect())
        }
        Place::MovedState => Err("CCLEAN_HOME is set, so nothing is closed here.".to_owned()),
    }
}

fn close_message(program: &[Process]) -> Vec<String> {
    program
        .iter()
        .flat_map(|process| ["/PID".to_owned(), process.id.to_string()])
        .collect()
}

/// Its end and exit code prove nothing, so nobody waits for them.
fn start(tool: &str, arguments: &[String]) -> Result<(), String> {
    let cannot = |err| format!("Windows could not be asked to close it: {err}");
    let mut command = Command::new(system_root().map_err(cannot)?.join(tool));
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console(&mut command);
    command.spawn().map(drop).map_err(cannot)
}

/// Those of `before` that run after `limit`; returns as soon as none does.
fn still_running(before: &[Process], limit: Duration) -> Result<Vec<Process>, String> {
    let started = Instant::now();
    loop {
        let now = processes(&Place::Pc)
            .map_err(|err| format!("It is unknown whether it closed: {err}."))?;
        let runs = |process: &&Process| now.iter().any(|other| other.is_same(process));
        let left: Vec<Process> = before.iter().filter(runs).cloned().collect();
        if left.is_empty() || started.elapsed() >= limit {
            return Ok(left);
        }
        thread::sleep(BETWEEN_LOOKS);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_program_without_a_window_is_left_running() {
        // It waits for its input, so closing that ends it, also when this test fails.
        let mut command = Command::new(system_root().unwrap().join(r"System32\findstr.exe"));
        command
            .arg("x")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_console(&mut command);
        let mut child = command.spawn().unwrap();
        let all = processes(&Place::Pc).unwrap();
        let program: Vec<Process> = all.into_iter().filter(|p| p.id == child.id()).collect();
        assert_eq!(program.len(), 1);
        assert!(program[0].bytes > 0);

        start(TASKKILL, &close_message(&program)).unwrap();
        let left = still_running(&program, Duration::from_secs(3)).unwrap();

        assert_eq!(left, program);
        assert!(child.try_wait().unwrap().is_none());

        let mut reused = program.clone();
        reused[0].started -= 1;
        assert!(still_running(&reused, Duration::ZERO).unwrap().is_empty());

        drop(child.stdin.take());
        child.wait().unwrap();
        let left = still_running(&program, Duration::from_secs(10)).unwrap();
        assert!(left.is_empty(), "{left:?}");
    }
}
