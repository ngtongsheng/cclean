use std::io::{self, BufRead, IsTerminal, Write};

use super::CliError;
use super::output::write_error;

/// Whether a person can be asked. Piped input is never an answer, and the question has to be
/// where they see it.
pub fn can_ask(json: bool) -> bool {
    !json && io::stdin().is_terminal() && io::stderr().is_terminal()
}

/// Shows what would be done and asks. Only for a caller for which `can_ask` is true.
pub fn confirm(preview: &str) -> Result<bool, CliError> {
    let mut stderr = io::stderr().lock();
    write!(stderr, "{preview}Do this? [y/N] ").map_err(write_error)?;
    stderr.flush().map_err(write_error)?;
    drop(stderr);
    read_yes(io::stdin().lock())
}

fn read_yes(mut input: impl BufRead) -> Result<bool, CliError> {
    let mut line = String::new();
    input
        .read_line(&mut line)
        .map_err(|err| CliError::Failed(format!("could not read answer: {err}")))?;
    let answer = line.trim();
    Ok(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"))
}

#[cfg(test)]
mod tests {
    use super::read_yes;

    #[test]
    fn only_a_yes_is_a_yes() {
        for yes in ["y\n", "Y\r\n", " yes \n"] {
            assert!(read_yes(yes.as_bytes()).unwrap(), "{yes:?}");
        }
        for no in ["", "\n", "n\n", "yess\n", "j\n"] {
            assert!(!read_yes(no.as_bytes()).unwrap(), "{no:?}");
        }
    }
}
