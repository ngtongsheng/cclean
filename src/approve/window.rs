//! The yes window: cclean once more, in a console of its own. It asks, and it does the work after
//! a yes, so the caller never waits for a person.

use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::launch::{hide_console, start_in_new_console};
use super::ticket::{mark_asked, revoke_ticket};
use super::{Place, Ticket, make_ticket};
use crate::apply::ApplyError;
use crate::state::{Lock, StateError, StateFolder};

/// Holds the ticket of the window. Never on the command line, which every program can read.
pub const TICKET_VARIABLE: &str = "CCLEAN_TICKET";

/// The typed input of a person, in a test home.
const ANSWER: &str = "stand-ins/answer.txt";

/// A started program is no proof of a window, so its lock is waited for. That takes a moment, but
/// a busy PC or a virus scanner can make it many seconds.
const COMES_UP_WITHIN: Duration = Duration::from_secs(30);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// What a person sees of the question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Window {
    Opened,
    /// Another question is on the screen. This one waits.
    Busy,
    NotOpened {
        why: String,
    },
}

/// Held by the window as long as it lives.
pub struct WindowLock {
    _lock: Lock,
}

/// `None` when another window is on the screen.
pub fn hold_window(state: &StateFolder) -> Result<Option<WindowLock>, StateError> {
    let lock = state.lock_window()?;
    Ok(lock.map(|lock| WindowLock { _lock: lock }))
}

/// Asks a person about a plan. From here on the plan waits for an answer, also when no window
/// opens. `program` is the full path of cclean. In a test home the answer comes from a file, and
/// what it asks for is done when this returns. `paths` is the `--paths` of the caller.
pub fn open_window(
    state: &StateFolder,
    place: &Place,
    program: &Path,
    plan_id: &str,
    paths: bool,
    now: SystemTime,
) -> Result<Window, ApplyError> {
    // Held until the window has its own lock, or two callers at once would open two.
    let opening = state.lock_opening()?;
    if opening.is_none() || state.is_window_open()? {
        // A new ticket here would take the place of the one of a window that is still starting.
        mark_asked(state, plan_id, now)?;
        return Ok(Window::Busy);
    }
    let ticket = make_ticket(state, plan_id, now)?;
    let mut arguments = vec!["ask", plan_id];
    if paths {
        arguments.push("--paths");
    }
    let not_opened = |why: String| Ok(Window::NotOpened { why });
    match place {
        Place::MovedState => {
            not_opened("CCLEAN_HOME is set, so no window opens on this PC".to_owned())
        }
        Place::TestHome(home) => {
            not_opened(match answer_from_file(home, program, &arguments, &ticket) {
                Ok(None) => "this is a test home, so no window opens".to_owned(),
                Ok(Some(error)) => {
                    format!("the question went to {ANSWER} and ended with an error: {error}")
                }
                Err(err) => format!("the file {ANSWER} could not be used: {err}"),
            })
        }
        Place::Pc => {
            let secret = (TICKET_VARIABLE, ticket.plain());
            if let Err(why) = start_in_new_console(program, &arguments, secret) {
                return not_opened(why);
            }
            if !comes_up(state, plan_id, &ticket, COMES_UP_WITHIN)? {
                let seconds = COMES_UP_WITHIN.as_secs();
                return not_opened(format!("no window came up within {seconds} s"));
            }
            Ok(Window::Opened)
        }
    }
}

/// Waits for the window that was given `ticket`. When none came `within` that time, the ticket
/// stops fitting, so a late window cannot ask after the caller was told that there is none.
fn comes_up(
    state: &StateFolder,
    plan_id: &str,
    ticket: &Ticket,
    within: Duration,
) -> Result<bool, StateError> {
    let started = Instant::now();
    while !state.is_window_open()? {
        if started.elapsed() > within {
            // A window that has used the ticket up is there after all.
            return Ok(!revoke_ticket(state, plan_id, ticket)?);
        }
        thread::sleep(LOOK_AGAIN);
    }
    Ok(true)
}

/// Without the file nobody answers, and the question waits. `Some` is the error that the asking
/// ended with; `Err` means that the file could not be used.
fn answer_from_file(
    home: &Path,
    program: &Path,
    arguments: &[&str],
    ticket: &Ticket,
) -> io::Result<Option<String>> {
    let typed = match File::open(home.join(ANSWER)) {
        Ok(typed) => typed,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let mut command = Command::new(program);
    command
        .args(arguments)
        .env(TICKET_VARIABLE, ticket.plain())
        .stdin(typed)
        .stdout(Stdio::null());
    hide_console(&mut command);
    let output = command.output()?;
    if output.status.success() {
        return Ok(None);
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Ok(Some(format!("{}, {}", output.status, said.trim())))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::{comes_up, hold_window};
    use crate::approve::{make_ticket, take_ticket};
    use crate::plan::save_plan;
    use crate::state::StateFolder;

    #[test]
    fn a_window_that_is_too_late_cannot_ask() {
        let dir = tempfile::tempdir().unwrap();
        let state = StateFolder::new(dir.path());
        let now = SystemTime::now();
        let plan = save_plan(&state, Vec::new(), None, now).unwrap().plan;
        let ticket = make_ticket(&state, &plan, now).unwrap();

        assert!(!comes_up(&state, &plan, &ticket, Duration::ZERO).unwrap());

        assert!(take_ticket(&state, &plan, &ticket).unwrap().is_none());
    }

    #[test]
    fn a_window_that_is_there_or_took_its_ticket_has_come_up() {
        let dir = tempfile::tempdir().unwrap();
        let state = StateFolder::new(dir.path());
        let now = SystemTime::now();
        let plan = save_plan(&state, Vec::new(), None, now).unwrap().plan;
        let ticket = make_ticket(&state, &plan, now).unwrap();

        let window = hold_window(&state).unwrap().unwrap();
        assert!(comes_up(&state, &plan, &ticket, Duration::ZERO).unwrap());
        assert!(take_ticket(&state, &plan, &ticket).unwrap().is_some());
        drop(window);

        // It asked and is gone again.
        assert!(comes_up(&state, &plan, &ticket, Duration::ZERO).unwrap());
    }
}
