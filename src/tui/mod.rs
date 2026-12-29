//! The full-screen app that `cclean` without a command opens in a terminal.

mod app;
mod clean;
mod jobs;
mod look;
mod menu;
#[cfg(test)]
mod test_home;
mod tick_list;

use std::io;
use std::sync::Arc;
use std::time::Duration;

use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event};

use crate::cli::CliError;
use crate::cli::session::Session;
use crate::cli::style::Paint;
use app::App;
use jobs::Jobs;
use look::Look;

/// How long to wait for a key before looking for answers again.
const TICK: Duration = Duration::from_millis(100);

/// Whether a call without a command opens the app: only for a person, at both ends of a terminal.
pub fn opens_app(stdin_terminal: bool, stdout_terminal: bool, json: bool) -> bool {
    stdin_terminal && stdout_terminal && !json
}

/// Runs until the user quits. The terminal is restored after an error here, and after a panic by
/// the hook that `try_init` installs.
pub fn run() -> Result<(), CliError> {
    let session = Session::from_env()?;
    let result = ratatui::try_init().and_then(|mut terminal| event_loop(&mut terminal, session));
    ratatui::restore();
    result.map_err(|err| CliError::Failed(format!("the app stopped: {err}")))
}

fn event_loop(terminal: &mut DefaultTerminal, session: Session) -> io::Result<()> {
    let look = Look::new(Paint::stdout().colours());
    let mut app = App::new(menu::ROWS, look, Arc::new(session));
    let jobs = Jobs::new();
    while !app.quit {
        for work in app.take_work() {
            jobs.spawn(work);
        }
        while let Some(answer) = jobs.next_answer() {
            // The panic hook of that thread has restored the terminal already, so the app cannot
            // go on.
            let answer = answer.map_err(|lost| io::Error::other(format!("{lost}; see above")))?;
            app.receive(answer);
        }
        terminal.draw(|frame| app.draw(frame))?;
        if event::poll(TICK)?
            && let Event::Key(key) = event::read()?
        {
            app.key(key);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::opens_app;

    #[test]
    fn only_a_person_at_a_terminal_gets_the_app() {
        for stdin in [false, true] {
            for stdout in [false, true] {
                for json in [false, true] {
                    let expected = stdin && stdout && !json;
                    assert_eq!(opens_app(stdin, stdout, json), expected);
                }
            }
        }
    }
}
