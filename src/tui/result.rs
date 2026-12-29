//! A change on its way, and what became of it.

use std::sync::Arc;

use cclean::{APPS, targets};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::text::Text;

use super::look::{self, Look};
use super::review::Chosen;
use super::scroll::ScrollText;
use crate::cli::output::human_bytes;

/// The screen while cclean changes something. It cannot be left.
pub struct Working {
    chosen: Arc<Chosen>,
    done: usize,
    freed_bytes: u64,
    /// Whether a key wanted to leave.
    refused: bool,
}

impl Working {
    pub fn new(chosen: Arc<Chosen>) -> Self {
        Self {
            chosen,
            done: 0,
            freed_bytes: 0,
            refused: false,
        }
    }

    pub fn is_at(&mut self, done: usize, freed_bytes: u64) {
        self.done = done;
        self.freed_bytes = freed_bytes;
    }

    /// Says that the app cannot be left now.
    pub fn refuse(&mut self) {
        self.refused = true;
    }

    pub fn draw(&self, frame: &mut Frame, look: Look) {
        let items = &self.chosen.items;
        let mut text = format!("{} of {} done", self.done, items.len());
        if self.freed_bytes > 0 {
            text.push_str(&format!(", {} freed", human_bytes(self.freed_bytes)));
        }
        text.push('\n');
        let is_admin = |id: &str| targets().any(|target| target.admin && target.id == id);
        if items.iter().any(|item| is_admin(&item.target)) {
            text.push_str("A Windows admin prompt may come.\n");
        }
        if items.iter().any(|item| item.target == APPS) {
            text.push_str("An uninstaller may ask in a window of its own.\n");
        }
        if self.refused {
            text.push_str("\nThis cannot be stopped halfway. Wait until it has ended.\n");
        }
        let body = look::frame(frame, look, "Working", "", "Wait until it has ended");
        frame.render_widget(Text::raw(text), body);
    }
}

pub struct Ended {
    text: ScrollText,
    removed_app: bool,
    /// The place that Esc leads to.
    before: &'static str,
}

/// Where a key in the result leads to.
pub enum Leave {
    Stay,
    Back,
    /// Only after a run that removed an app.
    Leftovers,
}

impl Ended {
    pub fn new(text: String, removed_app: bool, before: &'static str) -> Self {
        Self {
            text: ScrollText::new(text),
            removed_app,
            before,
        }
    }

    pub fn key(&mut self, code: KeyCode) -> Leave {
        if self.text.key(code) {
            return Leave::Stay;
        }
        match code {
            KeyCode::Esc | KeyCode::Left => Leave::Back,
            KeyCode::Char('l') if self.removed_app => Leave::Leftovers,
            _ => Leave::Stay,
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        self.text.fit(look::body(frame.area()));
        let leftovers = if self.removed_app {
            "l leftovers   "
        } else {
            ""
        };
        let keys = format!("{leftovers}Esc back to {}   Up/Down scroll", self.before);
        let body = look::frame(frame, look, "Result", "", &keys);
        self.text.draw(frame, body);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::SystemTime;

    use cclean::{Approval, Item, targets};

    use super::{Chosen, Look, Working};
    use crate::tui::test_home::screen;

    fn text(admin: bool) -> String {
        let target = targets().find(|target| target.admin == admin).unwrap();
        let item = Item {
            target: target.id.to_owned(),
            path: PathBuf::from("a"),
            bytes: 1,
            newest: None,
            unlisted: false,
            approval: Approval::Free,
            model: None,
            app: None,
            autostart: None,
            change: Vec::new(),
            package: None,
            startup: None,
        };
        let working = Working::new(Arc::new(Chosen {
            items: vec![item],
            made: SystemTime::now(),
            repoint_to: None,
            undo_of: None,
            not_put_back: Vec::new(),
        }));
        screen(80, 24, |frame| working.draw(frame, Look::new(false))).join("\n")
    }

    #[test]
    fn a_prompt_of_windows_is_announced_only_when_one_may_come() {
        assert!(text(true).contains("A Windows admin prompt may come."));
        assert!(!text(false).contains("prompt"));
    }
}
