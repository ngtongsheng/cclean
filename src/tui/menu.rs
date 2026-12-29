//! The first screen: what can be done.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;

use super::look::Look;

/// The width of the titles in front of the hints.
const TITLES: usize = 11;

/// What a row of the menu leads to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opens {
    Clean,
    Explore,
    Apps,
    Debloat,
    Optimise,
    Startup,
    Memory,
    Status,
    History,
}

pub struct Row {
    pub title: &'static str,
    pub hint: &'static str,
    pub opens: Opens,
}

/// A row is added here together with its screen.
pub const ROWS: &[Row] = &[
    Row {
        title: "Clean",
        hint: "caches, temp, build output",
        opens: Opens::Clean,
    },
    Row {
        title: "Explore",
        hint: "what fills the disk",
        opens: Opens::Explore,
    },
    Row {
        title: "Apps",
        hint: "remove programs and leftovers",
        opens: Opens::Apps,
    },
    Row {
        title: "Debloat",
        hint: "Store apps, ads, tracking, AI",
        opens: Opens::Debloat,
    },
    Row {
        title: "Optimise",
        hint: "caches of Windows, repairs",
        opens: Opens::Optimise,
    },
    Row {
        title: "Startup",
        hint: "what starts at sign-in",
        opens: Opens::Startup,
    },
    Row {
        title: "Memory",
        hint: "running programs, and closing them",
        opens: Opens::Memory,
    },
    Row {
        title: "Status",
        hint: "how the PC is doing",
        opens: Opens::Status,
    },
    Row {
        title: "History",
        hint: "earlier runs, undo, what waits",
        opens: Opens::History,
    },
];

pub const KEYS: &str = "Up/Down move   Enter open   q quit";

pub fn draw(frame: &mut Frame, area: Rect, look: Look, rows: &[Row], marked: usize) {
    for (index, (row, line)) in rows.iter().zip(area.rows()).enumerate() {
        let (sign, style) = if index == marked {
            (">", look.marked())
        } else {
            (" ", Style::new())
        };
        let text = format!("{sign} {:<TITLES$}{}", row.title, row.hint);
        frame.render_widget(Line::styled(text, style), line);
    }
}
