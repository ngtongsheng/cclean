//! The yes window: cclean once more, in a console of its own. It asks, and it does the work after
//! a yes, so the caller never waits for a person.

use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::launch::{hide_console, start_in_new_console};
use super::{Place, Ticket, make_ticket};
use crate::apply::ApplyError;
use crate::state::{Lock, StateError, StateFolder};

/// Holds the ticket of the window. Never on the command line, which every program can read.
pub const TICKET_VARIABLE: &str = "CCLEAN_TICKET";

/// The typed input of a person, in a test home.
const ANSWER: &str = "stand-ins/answer.txt";

/// A started program is no proof of a window, so its lock is waited for. That takes a moment, but
/// a busy PC or a virus scanner can make it seconds.
const COMES_UP_WITHIN: Duration = Duration::from_secs(10);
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
/// what it asks for is done when this returns.
pub fn open_window(
    state: &StateFolder,
    place: &Place,
    program: &Path,
    plan_id: &str,
    now: SystemTime,
) -> Result<Window, ApplyError> {
    let ticket = make_ticket(state, plan_id, now)?;
    // Until the window has its own lock, or two callers at once would open two.
    let Some(_opening) = state.lock_opening()? else {
        return Ok(Window::Busy);
    };
    if state.is_window_open()? {
        return Ok(Window::Busy);
    }
    let not_opened = |why: String| Ok(Window::NotOpened { why });
    match place {
        Place::MovedState => {
            not_opened("CCLEAN_HOME is set, so no window opens on this PC".to_owned())
        }
        Place::TestHome(home) => {
            not_opened(match answer_from_file(home, program, plan_id, &ticket) {
                Ok(()) => "this is a test home, so no window opens".to_owned(),
                Err(err) => format!("the answer in {ANSWER} did not work: {err}"),
            })
        }
        Place::Pc => {
            let secret = (TICKET_VARIABLE, ticket.plain());
            if let Err(why) = start_in_new_console(program, &["ask", plan_id], secret) {
                return not_opened(why);
            }
            let started = Instant::now();
            while !state.is_window_open()? {
                if started.elapsed() > COMES_UP_WITHIN {
                    let seconds = COMES_UP_WITHIN.as_secs();
                    return not_opened(format!("no window came up within {seconds} s"));
                }
                thread::sleep(LOOK_AGAIN);
            }
            Ok(Window::Opened)
        }
    }
}

/// Without the file nobody answers, and the question waits.
fn answer_from_file(home: &Path, program: &Path, plan_id: &str, ticket: &Ticket) -> io::Result<()> {
    let typed = match File::open(home.join(ANSWER)) {
        Ok(typed) => typed,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    let mut command = Command::new(program);
    command
        .args(["ask", plan_id])
        .env(TICKET_VARIABLE, ticket.plain())
        .stdin(typed)
        .stdout(Stdio::null());
    hide_console(&mut command);
    let output = command.output()?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(io::Error::other(format!(
        "{}, {}",
        output.status,
        said.trim()
    )))
}
