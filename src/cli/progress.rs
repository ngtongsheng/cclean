//! One line on stderr that rewrites itself while a person waits.

use std::io::{self, IsTerminal, Stderr, Write};

pub struct ProgressLine<W: Write = Stderr> {
    out: W,
    on: bool,
    /// Width of what is on the line now.
    width: usize,
}

impl ProgressLine {
    pub fn new(json: bool) -> Self {
        let stderr = io::stderr();
        let terminal = stderr.is_terminal();
        Self::to(stderr, terminal, json)
    }
}

impl<W: Write> ProgressLine<W> {
    fn to(out: W, terminal: bool, json: bool) -> Self {
        Self {
            out,
            on: terminal && !json,
            width: 0,
        }
    }

    /// Progress is best effort: a line that cannot be written stops nothing.
    pub fn show(&mut self, text: &str) {
        if !self.on {
            return;
        }
        let _ = write!(self.out, "\r{text:<width$}", width = self.width);
        let _ = self.out.flush();
        self.width = text.chars().count();
    }
}

/// The line is gone before anything else is printed.
impl<W: Write> Drop for ProgressLine<W> {
    fn drop(&mut self) {
        if self.width > 0 {
            let _ = write!(self.out, "\r{:width$}\r", "", width = self.width);
            let _ = self.out.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ProgressLine;

    fn written(terminal: bool, json: bool) -> String {
        let mut out = Vec::new();
        {
            let mut line = ProgressLine::to(&mut out, terminal, json);
            line.show("Looking: 100 B");
            line.show("Done");
        }
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn rewrites_one_line_and_clears_it() {
        assert_eq!(
            written(true, false),
            "\rLooking: 100 B\rDone          \r    \r"
        );
    }

    #[test]
    fn writes_nothing_with_json_or_without_a_terminal() {
        assert_eq!(written(true, true), "");
        assert_eq!(written(false, false), "");
    }
}
