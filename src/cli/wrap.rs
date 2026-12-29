//! Text for the yes window, where a path must not be able to look like a line of cclean.

/// Less than the 80 of the narrowest usual console.
const COLUMNS: usize = 78;
/// Begins each further row of a line that was too long. Deeper than any line of cclean.
const GOES_ON: &str = "        ";

/// Control characters become spaces, so the text cannot begin a new line.
pub fn one_line(text: &str) -> String {
    text.replace(char::is_control, " ")
}

/// Breaks the lines that are too long and sets the rest of each in.
pub fn wrapped(text: &str) -> String {
    wrapped_to(text, COLUMNS)
}

/// The same for a window with this many columns.
pub fn wrapped_to(text: &str, columns: usize) -> String {
    let mut rows = String::new();
    for line in text.lines() {
        let line = one_line(line);
        let (mut rest, mut indent) = (line.as_str(), "");
        while let Some(room) = first_too_far(rest, columns - indent.len()) {
            let end = match rest[..room].rfind(' ') {
                Some(space) if !rest[..space].trim_start().is_empty() => space + 1,
                _ => room,
            };
            rows.push_str(&format!("{indent}{}\n", rest[..end].trim_end()));
            (rest, indent) = (&rest[end..], GOES_ON);
        }
        rows.push_str(&format!("{indent}{rest}\n"));
    }
    rows
}

/// Where the first letter begins that has no room in this many columns.
fn first_too_far(text: &str, columns: usize) -> Option<usize> {
    let mut used = 0;
    text.char_indices().find_map(|(at, letter)| {
        // Letters such as the Chinese ones take two. Counting one too many only breaks early.
        used += if letter < '\u{1100}' { 1 } else { 2 };
        (used > columns).then_some(at)
    })
}

#[cfg(test)]
mod tests {
    use super::{COLUMNS, GOES_ON, one_line, wrapped};

    #[test]
    fn a_long_path_stays_set_in_and_whole() {
        let path = format!("C:\\{}", "long folder\\".repeat(20));
        let text = wrapped(&format!("  Path: {path}\nTotal: 1 item\n"));

        let rows: Vec<&str> = text.lines().collect();
        assert!(rows.iter().all(|row| row.len() <= COLUMNS), "{text}");
        assert_eq!(rows.last(), Some(&"Total: 1 item"));
        assert!(
            rows[1..rows.len() - 1]
                .iter()
                .all(|r| r.starts_with(GOES_ON))
        );
        let letters = |text: &str| text.replace([' ', '\n'], "");
        assert_eq!(
            letters(&rows[..rows.len() - 1].concat()),
            letters(&format!("Path: {path}"))
        );
    }

    #[test]
    fn wide_letters_without_a_space_are_broken() {
        let text = wrapped(&"\u{4e00}".repeat(60));
        assert_eq!(text.lines().next().unwrap().chars().count(), COLUMNS / 2);
        assert_eq!(text.lines().count(), 2);
    }

    #[test]
    fn control_characters_become_spaces() {
        assert_eq!(one_line("a\nTotal\r\x1b[2Jb\u{9b}c"), "a Total  [2Jb c");
    }
}
