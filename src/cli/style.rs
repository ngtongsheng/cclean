//! Colour, only for a person at a terminal.

use std::env;
use std::io::{self, IsTerminal};

#[derive(Debug, Clone, Copy)]
pub struct Paint {
    on: bool,
}

impl Paint {
    pub fn stdout() -> Self {
        Self::of(io::stdout().is_terminal())
    }

    pub fn stderr() -> Self {
        Self::of(io::stderr().is_terminal())
    }

    pub fn none() -> Self {
        Self { on: false }
    }

    /// For the app, which colours with the terminal's own colours and not with codes in text.
    pub fn colours(self) -> bool {
        self.on
    }

    fn of(terminal: bool) -> Self {
        let set = |name| env::var_os(name).is_some_and(|value| !value.is_empty());
        // An old Windows console prints the codes as text. Windows Terminal and the shells
        // that set TERM read them.
        let reads_codes = set("WT_SESSION") || set("TERM");
        Self {
            on: terminal && reads_codes && !set("NO_COLOR"),
        }
    }

    pub fn heading(self, text: &str) -> String {
        self.wrap("1", text)
    }

    pub fn bad(self, text: &str) -> String {
        self.wrap("31", text)
    }

    fn wrap(self, code: &str, text: &str) -> String {
        if self.on {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }
}
