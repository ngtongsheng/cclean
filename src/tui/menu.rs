//! The first screen: what can be done.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line;

use super::app::Screen;
use super::look::Look;

/// The width of the titles in front of the hints.
const TITLES: usize = 11;

pub struct Row {
    pub title: &'static str,
    pub hint: &'static str,
    /// What the row opens.
    pub screen: Screen,
}

/// A row is added here together with its screen.
pub const ROWS: &[Row] = &[];

pub fn keys(rows: &[Row]) -> &'static str {
    if rows.is_empty() {
        "q quit"
    } else {
        "Up/Down move   Enter open   q quit"
    }
}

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
