//! The Status screen: the text of `cclean status`, and below it what could not be read.

use cclean::read_status;
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::text::Line;

use super::look::{self, Look};
use super::scroll::ScrollText;
use crate::cli::session::Session;
use crate::cli::status;
use crate::cli::style::Paint;
use crate::cli::wrap::one_line;

/// Takes some seconds.
pub fn find(session: &Session) -> String {
    let found = read_status(&session.roots, &session.place);
    let mut text = status::text(&found, Paint::none());
    if !found.unread.is_empty() {
        text.push('\n');
    }
    for why in &found.unread {
        text.push_str(&format!("not read: {}\n", one_line(why)));
    }
    text
}

/// What a key leads to.
pub enum Reply {
    Stay,
    Back,
    Again,
}

pub struct Status {
    /// Until the reading ends.
    read: Option<ScrollText>,
}

impl Status {
    pub fn new() -> Self {
        Self { read: None }
    }

    pub fn found(&mut self, text: String) {
        self.read = Some(ScrollText::new(text));
    }

    pub fn key(&mut self, code: KeyCode) -> Reply {
        if matches!(code, KeyCode::Esc | KeyCode::Left) {
            return Reply::Back;
        }
        if let Some(text) = &mut self.read
            && !text.key(code)
            && matches!(code, KeyCode::Char('r' | 'R'))
        {
            return Reply::Again;
        }
        Reply::Stay
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        let Some(text) = &mut self.read else {
            let body = look::frame(frame, look, "Status", "", "Esc back");
            frame.render_widget(Line::raw("Looking..."), body);
            return;
        };
        text.fit(look::body(frame.area()));
        let keys = "r read again   Up/Down scroll   Esc back";
        let body = look::frame(frame, look, "Status", "", keys);
        text.draw(frame, body);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use ratatui::crossterm::event::KeyCode;

    use crate::tui::test_home::{Driven, TestHome};

    fn stand_in(home: &TestHome, text: &str) {
        let folder = home.path().join("stand-ins");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("status.json"), text).unwrap();
    }

    #[test]
    fn a_finding_is_shown_and_a_broken_reading_is_unknown() {
        let home = TestHome::new();
        stand_in(
            &home,
            r#"{"drives":[{"path":"C:\\","total_bytes":1000,"available_bytes":50}]}"#,
        );
        let mut app = Driven::new(Arc::new(home.session()));
        app.open("Status");
        let text = app.text();
        assert!(text.contains("Needs attention"), "{text}");
        assert!(text.contains("50 B free of"), "{text}");

        stand_in(&home, "{");
        app.press(KeyCode::Char('r'));
        let text = app.text_at(80, 40);
        assert!(text.contains("unknown"), "{text}");
        assert!(text.contains("not read: "), "{text}");

        app.press(KeyCode::Esc);
        assert!(app.marked().starts_with("> Status"));
    }
}
