//! Colours, and the frame around every screen: title, rule and key line.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

/// Below this size the app only asks for a larger window, so that no text is cut.
const MIN_WIDTH: u16 = 60;
const MIN_HEIGHT: u16 = 15;

#[derive(Debug, Clone, Copy)]
pub struct Look {
    colour: bool,
}

impl Look {
    /// `colour` is what `src/cli/style.rs` allows.
    pub fn new(colour: bool) -> Self {
        Self { colour }
    }

    pub fn heading(self) -> Style {
        Style::new().add_modifier(Modifier::BOLD)
    }

    /// The row under the cursor. It has a `>` too, so colour is never the only sign.
    pub fn marked(self) -> Style {
        let style = self.heading();
        if self.colour {
            style.fg(Color::Cyan)
        } else {
            style
        }
    }
}

pub fn fits(area: Rect) -> bool {
    area.width >= MIN_WIDTH && area.height >= MIN_HEIGHT
}

pub fn too_small(frame: &mut Frame, may_quit: bool) {
    let quits = if may_quit { " q quits." } else { "" };
    let text = format!(
        "Make the window larger: at least {MIN_WIDTH} columns and {MIN_HEIGHT} rows.{quits}"
    );
    frame.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }), frame.area());
}

/// Title, rule, room and key line.
fn parts(area: Rect) -> [Rect; 4] {
    Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area)
}

/// The room that `frame` returns, for a screen whose keys depend on what fits in it.
pub fn body(area: Rect) -> Rect {
    let [_, _, body, _] = parts(area);
    body
}

/// Draws the title with `right` at its end, the rule and the key line, and returns the room
/// between them.
pub fn frame(frame: &mut Frame, look: Look, title: &str, right: &str, keys: &str) -> Rect {
    let [head, rule, body, foot] = parts(frame.area());
    frame.render_widget(Line::styled(title, look.heading()), head);
    frame.render_widget(Line::raw(right).right_aligned(), head);
    frame.render_widget(Line::raw("-".repeat(usize::from(rule.width))), rule);
    frame.render_widget(Line::raw(keys), foot);
    body
}
