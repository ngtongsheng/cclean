//! A list of things that each go by an id, such as the Debloat and Optimise screens. Enter hands
//! the ticked ids to the command's own `selection`.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::text::{Line, Text};

use super::clean::draw_below;
use super::look::{self, Look};
use super::tick_list::{Row, TickList};
use crate::cli::CliError;
use crate::cli::selection::Selection;
use crate::cli::session::Session;
use crate::cli::wrap::wrapped_to;

/// Makes the items of ids, as the command does.
pub type Select = fn(&[String], &Session) -> Result<Selection, CliError>;

/// One row of the list.
pub struct Entry {
    pub id: &'static str,
    /// The answer to `?`.
    pub why: String,
    /// With one part, which the tick takes.
    pub row: Row,
}

/// What a key leads to.
#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Stay,
    Back,
    /// The ticked ids are to become items.
    Make(Vec<String>),
}

pub struct Picker {
    title: &'static str,
    pub select: Select,
    /// Until the reading ends.
    listed: Option<Listed>,
}

struct Listed {
    list: TickList,
    ids: Vec<&'static str>,
    whys: Vec<String>,
    /// What is said when there is no row.
    empty: &'static str,
    /// Lines below the list.
    notes: Vec<String>,
    /// Whether `?` shows its answer, until a key closes it.
    asked: bool,
    /// Whether Enter found nothing ticked, until the next key.
    nothing_ticked: bool,
}

impl Picker {
    pub fn new(title: &'static str, select: Select) -> Self {
        Self {
            title,
            select,
            listed: None,
        }
    }

    pub fn listed(&mut self, entries: Vec<Entry>, empty: &'static str, notes: Vec<String>) {
        let (mut ids, mut whys, mut rows) = (Vec::new(), Vec::new(), Vec::new());
        for entry in entries {
            ids.push(entry.id);
            whys.push(entry.why);
            rows.push(entry.row);
        }
        self.listed = Some(Listed {
            list: TickList::new(rows),
            ids,
            whys,
            empty,
            notes,
            asked: false,
            nothing_ticked: false,
        });
    }

    pub fn key(&mut self, code: KeyCode) -> Reply {
        let is_back = matches!(code, KeyCode::Esc | KeyCode::Left);
        match &mut self.listed {
            Some(listed) => listed.key(code),
            None if is_back => Reply::Back,
            None => Reply::Stay,
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        match &mut self.listed {
            Some(listed) => listed.draw(frame, look, self.title),
            None => {
                let body = look::frame(frame, look, self.title, "", "Esc back");
                frame.render_widget(Line::raw("Looking..."), body);
            }
        }
    }
}

impl Listed {
    fn key(&mut self, code: KeyCode) -> Reply {
        self.nothing_ticked = false;
        if std::mem::take(&mut self.asked) {
            return Reply::Stay;
        }
        match code {
            KeyCode::Esc | KeyCode::Left => return Reply::Back,
            KeyCode::Char('?') => self.asked = !self.ids.is_empty(),
            KeyCode::Enter if !self.ids.is_empty() => {
                let ticked: Vec<String> = self
                    .ids
                    .iter()
                    .zip(self.list.parts())
                    .filter(|(_, part)| part.ticked)
                    .map(|(id, _)| (*id).to_owned())
                    .collect();
                self.nothing_ticked = ticked.is_empty();
                if !self.nothing_ticked {
                    return Reply::Make(ticked);
                }
            }
            _ => self.list.key(code),
        }
        Reply::Stay
    }

    fn draw(&mut self, frame: &mut Frame, look: Look, title: &str) {
        if self.asked
            && let Some(why) = self.whys.get(self.list.marked())
        {
            let body = look::frame(frame, look, title, "", "Any key closes this");
            let text = wrapped_to(why, usize::from(body.width));
            frame.render_widget(Text::raw(text), body);
            return;
        }
        let (selected, keys) = if self.ids.is_empty() {
            (String::new(), "Esc back")
        } else if self.list.can_tick() {
            let keys = "Space select   ? why   Enter review   Esc back";
            (self.list.selected(), keys)
        } else {
            (self.list.selected(), "? why   Enter review   Esc back")
        };
        let body = look::frame(frame, look, title, &selected, keys);
        let below = if self.nothing_ticked {
            Some("Nothing is selected.".to_owned())
        } else {
            let notes = wrapped_to(&self.notes.join("\n"), usize::from(body.width));
            Some(notes.trim_end().to_owned()).filter(|notes| !notes.is_empty())
        };
        let list = draw_below(frame, body, &below);
        if self.ids.is_empty() {
            frame.render_widget(Line::raw(self.empty), list);
        } else {
            self.list.draw(frame, list, look);
        }
    }
}
