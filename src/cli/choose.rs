//! The numbered choice of models, for a person who named none.

use std::io::{self, BufRead, Write};

use cclean::Item;

use super::CliError;
use super::output::{human_bytes, write_error};

/// Shows the models that nothing uses and reads which ones to take. Empty means none.
pub fn models(found: &[Item]) -> Result<Vec<Item>, CliError> {
    let candidates: Vec<&Item> = found
        .iter()
        .filter(|item| {
            item.model
                .as_ref()
                .is_some_and(|model| model.active != Some(true))
        })
        .collect();
    if candidates.is_empty() {
        return Ok(Vec::new());
    }
    {
        let mut stderr = io::stderr().lock();
        for (index, item) in candidates.iter().enumerate() {
            writeln!(
                stderr,
                "{}. {} ({})",
                index + 1,
                item.path.display(),
                human_bytes(item.bytes)
            )
            .map_err(write_error)?;
        }
        write!(
            stderr,
            "Select models to delete (numbers, comma separated; empty cancels): "
        )
        .map_err(write_error)?;
        stderr.flush().map_err(write_error)?;
    }
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|err| CliError::Failed(format!("could not read selection: {err}")))?;
    Ok(parse_selection(&line, candidates.len())?
        .into_iter()
        .map(|index| candidates[index].clone())
        .collect())
}

fn parse_selection(line: &str, count: usize) -> Result<Vec<usize>, CliError> {
    let mut selected = Vec::new();
    for token in line
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|token| !token.is_empty())
    {
        let Ok(number) = token.parse::<usize>() else {
            return Err(CliError::Usage(format!(
                "invalid selection \"{token}\"; enter numbers from 1 to {count}"
            )));
        };
        if number == 0 || number > count {
            return Err(CliError::Usage(format!(
                "selection \"{token}\" is out of range; enter numbers from 1 to {count}"
            )));
        }
        if !selected.contains(&(number - 1)) {
            selected.push(number - 1);
        }
    }
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::{CliError, parse_selection};

    fn usage_message(result: Result<Vec<usize>, CliError>) -> String {
        match result.unwrap_err() {
            CliError::Usage(message) => message,
            other => panic!("expected usage error, got {other:?}"),
        }
    }

    #[test]
    fn parses_comma_and_space_separated_selection_and_dedupes() {
        assert_eq!(parse_selection("1, 3 2,1", 3).unwrap(), vec![0, 2, 1]);
        assert_eq!(parse_selection(" 2 ", 2).unwrap(), vec![1]);
        assert!(parse_selection(" ", 3).unwrap().is_empty());
        assert!(parse_selection(",", 3).unwrap().is_empty());
    }

    #[test]
    fn rejects_non_number_and_out_of_range_tokens() {
        let error = usage_message(parse_selection("1, abc", 3));
        assert!(error.contains("abc"), "{error}");
        let error = usage_message(parse_selection("0", 3));
        assert!(error.contains("0"), "{error}");
        let error = usage_message(parse_selection("4", 3));
        assert!(error.contains("4"), "{error}");
    }
}
