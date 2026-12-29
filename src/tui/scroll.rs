//! Text that is longer than the window, moved with the keys.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::text::Text;

use crate::cli::wrap::wrapped_to;

pub struct ScrollText {
    text: String,
    /// The lines as they fit the window.
    lines: Vec<String>,
    /// The first line that is shown.
    top: usize,
    height: usize,
}

impl ScrollText {
    pub fn new(text: String) -> Self {
        Self {
            text,
            lines: Vec::new(),
            top: 0,
            height: 0,
        }
    }

    /// Whether the key is one that scrolls.
    pub fn key(&mut self, code: KeyCode) -> bool {
        let page = self.height.saturating_sub(1);
        let top = match code {
            KeyCode::Up => self.top.saturating_sub(1),
            KeyCode::Down => self.top + 1,
            KeyCode::PageUp => self.top.saturating_sub(page),
            KeyCode::PageDown => self.top + page,
            KeyCode::Home => 0,
            KeyCode::End => self.lines.len(),
            _ => return false,
        };
        self.top = top.min(self.last_top());
        true
    }

    /// Breaks the text for this room. Returns how many lines follow below it.
    pub fn fit(&mut self, area: Rect) -> usize {
        let text = wrapped_to(&self.text, usize::from(area.width));
        self.lines = text.lines().map(str::to_owned).collect();
        self.height = usize::from(area.height);
        self.top = self.top.min(self.last_top());
        self.last_top() - self.top
    }

    /// Draws what `fit` found room for.
    pub fn draw(&self, frame: &mut Frame, area: Rect) {
        let shown = self.lines.iter().skip(self.top).take(self.height);
        let text: Text = shown.map(String::as_str).collect();
        frame.render_widget(text, area);
    }

    fn last_top(&self) -> usize {
        self.lines.len().saturating_sub(self.height)
    }
}
