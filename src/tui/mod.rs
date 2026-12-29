//! The full-screen app that `cclean` without a command opens in a terminal.

mod app;
mod apps;
mod change;
mod clean;
mod debloat;
mod explore;
mod explore_ticks;
mod history;
mod jobs;
mod kept_model;
mod look;
mod memory;
mod menu;
mod optimise;
mod pick;
mod result;
mod review;
mod scroll;
mod startup;
mod status;
#[cfg(test)]
mod test_home;
mod tick_list;
mod turns;

use std::sync::Arc;

use crate::cli::CliError;
use crate::cli::session::Session;
use crate::cli::style::Paint;
use app::App;
use look::Look;
use turns::TerminalKeys;

/// Whether a call without a command opens the app: only for a person, at both ends of a terminal.
pub fn opens_app(stdin_terminal: bool, stdout_terminal: bool, json: bool) -> bool {
    stdin_terminal && stdout_terminal && !json
}

/// Runs until the user quits. The terminal is restored after an error here, and after a panic by
/// the hook that `try_init` installs.
pub fn run() -> Result<(), CliError> {
    let session = Session::from_env()?;
    let look = Look::new(Paint::stdout().colours());
    let mut app = App::new(menu::ROWS, look, Arc::new(session));
    let result = ratatui::try_init()
        .and_then(|mut terminal| turns::run(&mut app, &mut terminal, &mut TerminalKeys));
    ratatui::restore();
    result.map_err(|err| CliError::Failed(format!("the app stopped: {err}")))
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
