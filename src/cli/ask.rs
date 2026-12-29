//! What runs in the yes window: one plan, the answer of a person, and the work after a yes.
//! Closing the window is no answer.

use std::env;
use std::io::{self, BufRead, ErrorKind, IsTerminal, Write};
use std::thread;
use std::time::{Duration, Instant};

use cclean::{
    ApplyError, Consent, Place, TICKET_VARIABLE, Ticket, decline, hold_window, take_ticket,
};
use clap::Args;

use super::output::write_error;
use super::session::Session;
use super::style::Paint;
use super::wrap::wrapped;
use super::{CliError, apply, report};

/// The window can take the focus, so what is typed right after it opens was meant for another
/// one.
const DEAF: Duration = Duration::from_secs(1);
/// Time to read the result before the window closes.
const LINGER: Duration = Duration::from_secs(3);
/// The same for a problem, which is longer and says what to do.
const LINGER_PROBLEM: Duration = Duration::from_secs(20);

#[derive(Debug, Args)]
pub struct AskArgs {
    /// The plan that waits for a yes
    pub plan: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    Yes,
    No,
}

pub fn run(args: &AskArgs, json: bool, paths: bool) -> Result<(), CliError> {
    if json {
        return Err(CliError::Usage(
            "ask talks to a person, so it has no --json".to_owned(),
        ));
    }
    let Some(ticket) = env::var(TICKET_VARIABLE).ok().map(Ticket::from) else {
        return Err(no_right_to_ask(&args.plan));
    };
    let session = Session::from_env()?;
    let in_window = io::stdin().is_terminal() && io::stdout().is_terminal();
    // Only a person answers. A file does it for them in a test home.
    if !in_window && !matches!(session.place, Place::TestHome(_)) {
        return Err(CliError::Failed("there is no window to ask in".to_owned()));
    }

    let (_lock, result) = match hold_window(&session.state) {
        Ok(Some(lock)) => (
            Some(lock),
            dialog(&session, &args.plan, &ticket, in_window, paths),
        ),
        Ok(None) => {
            let message = format!(
                "another question is on the screen; plan {} still waits",
                args.plan
            );
            (None, Err(CliError::Failed(message)))
        }
        Err(err) => (None, Err(err.into())),
    };
    if in_window {
        if let Err(err) = &result {
            // A window that cannot be written to has nobody to tell.
            let _ = say(err.message());
        }
        thread::sleep(if result.is_ok() {
            LINGER
        } else {
            LINGER_PROBLEM
        });
    }
    result
}

fn no_right_to_ask(plan: &str) -> CliError {
    CliError::Usage(format!(
        "only the window that cclean opens can ask about plan {plan}; run `cclean answer {plan}`"
    ))
}

fn dialog(
    session: &Session,
    plan_id: &str,
    ticket: &Ticket,
    in_window: bool,
    paths: bool,
) -> Result<(), CliError> {
    let plan =
        take_ticket(&session.state, plan_id, ticket)?.ok_or_else(|| no_right_to_ask(plan_id))?;
    let (shown, models) = apply::look_at(session, &plan)?;
    say(&report::question(&plan, models.as_ref(), paths))?;
    say("  yes  do it\n  no   change nothing, now or later\n\n\
         Type yes or no, then Enter. Closing this window is no answer.")?;

    let opened = Instant::now();
    let is_deaf = || in_window && opened.elapsed() < DEAF;
    loop {
        let Some(answer) = read_answer(io::stdin().lock(), io::stdout(), is_deaf) else {
            return say("\nNo answer. The question stays open.");
        };
        let refused = match answer {
            Answer::Yes => {
                match apply::with_progress(session, plan_id, Consent::Person(shown), false) {
                    Ok(run) => {
                        say(&format!("\n{}", report::run(&run, paths, Paint::none())))?;
                        return apply::outcome(&run);
                    }
                    Err(err) => err,
                }
            }
            Answer::No => match decline(&session.state, plan_id) {
                Ok(()) => return say("\nNothing was changed."),
                Err(err) => err,
            },
        };
        match refused {
            ApplyError::Busy { .. } => say(&format!("Not now: {refused}."))?,
            _ => return Err(refused.into()),
        }
    }
}

fn say(text: &str) -> Result<(), CliError> {
    writeln!(io::stdout().lock(), "{}", wrapped(text)).map_err(write_error)
}

/// Asks until there is an answer. `None` at the end of the input.
fn read_answer(
    mut input: impl BufRead,
    mut output: impl Write,
    is_deaf: impl Fn() -> bool,
) -> Option<Answer> {
    loop {
        write!(output, "Your answer: ").ok()?;
        output.flush().ok()?;
        let mut line = String::new();
        match input.read_line(&mut line) {
            Ok(0) => return None,
            Ok(_) => {}
            // Not text, so not an answer.
            Err(err) if err.kind() == ErrorKind::InvalidData => {}
            Err(_) => return None,
        }
        if is_deaf() {
            continue;
        }
        match line.trim().to_lowercase().as_str() {
            "yes" => return Some(Answer::Yes),
            "no" => return Some(Answer::No),
            _ => writeln!(output, "Only the whole word yes or no is an answer.").ok()?,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::Duration;

    use super::{Answer, DEAF, read_answer};

    fn answer(typed: &[u8]) -> (Option<Answer>, usize) {
        let mut window = Vec::new();
        let answer = read_answer(typed, &mut window, || false);
        let window = String::from_utf8(window).unwrap();
        (answer, window.matches("Your answer: ").count())
    }

    #[test]
    fn only_a_whole_word_is_an_answer() {
        assert_eq!(answer(b" YES \r\nno\n"), (Some(Answer::Yes), 1));
        assert_eq!(
            answer(b"y\nyess\n\n\xff\nyes no\nno\nyes\n"),
            (Some(Answer::No), 6)
        );
        assert_eq!(answer(b"what"), (None, 2));
    }

    #[test]
    fn what_is_typed_in_the_first_second_is_no_answer() {
        let clock = Cell::new(Duration::ZERO);
        // Each line comes 600 ms after the one before it.
        let is_deaf = || {
            clock.set(clock.get() + Duration::from_millis(600));
            clock.get() < DEAF
        };
        let answer = read_answer(&b"yes\nno\n"[..], Vec::new(), is_deaf);
        assert_eq!(answer, Some(Answer::No));
    }
}
