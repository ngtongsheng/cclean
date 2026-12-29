//! What would happen, before a person says yes to it. Only `y` is a yes.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use cclean::{Item, NotPutBack, PlanHash};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::text::Line;

use super::look::{self, Look};
use super::scroll::ScrollText;
use crate::cli::report;

/// What a person picked.
#[derive(Debug, PartialEq, Eq)]
pub struct Chosen {
    pub items: Vec<Item>,
    /// The time from before the reading that found the items.
    pub made: SystemTime,
    /// The model that launchers of a deleted one get.
    pub repoint_to: Option<PathBuf>,
    /// The run that this undoes, and what of it stays as it is.
    pub undo_of: Option<String>,
    pub not_put_back: Vec<NotPutBack>,
}

/// A plan that is saved already, and the hash of it as it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub plan: String,
    pub hash: PlanHash,
}

/// What a key on a screen leads to.
pub enum Step {
    Stay,
    Back,
    Review(Chosen),
}

/// What a key in the review leads to.
#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Stay,
    Back,
    Yes,
}

pub struct Review {
    chosen: Arc<Chosen>,
    /// What was left out of the choice and why, or empty.
    left_out: String,
    /// Set for a waiting question: a yes applies this plan and saves none.
    saved: Option<Saved>,
    state: State,
}

enum State {
    /// The text is being made.
    Preparing,
    /// Why it cannot be done.
    Refused(ScrollText),
    Asking {
        text: ScrollText,
        drawn: bool,
        /// Off until the keys from before the first drawing were thrown away.
        listens: bool,
        /// Whether the end was on the screen once.
        end_seen: bool,
    },
}

impl Review {
    /// With nothing left to do there is only `left_out` to read, and nothing to say yes to.
    pub fn new(chosen: Arc<Chosen>, left_out: String) -> Self {
        let state = if chosen.items.is_empty() {
            State::Refused(ScrollText::new(format!("{left_out}\nNothing was changed.")))
        } else {
            State::Preparing
        };
        Self {
            chosen,
            left_out,
            saved: None,
            state,
        }
    }

    /// The question about a saved plan, which keeps waiting until it gets a yes.
    pub fn of_saved(chosen: Arc<Chosen>, saved: Saved, text: String) -> Self {
        let mut review = Self::new(chosen, String::new());
        review.saved = Some(saved);
        review.prepared(Ok(text));
        review
    }

    pub fn saved(&self) -> Option<Saved> {
        self.saved.clone()
    }

    pub fn chosen(&self) -> Arc<Chosen> {
        Arc::clone(&self.chosen)
    }

    /// Takes the text to agree to, or why there is none.
    pub fn prepared(&mut self, question: Result<String, String>) {
        self.state = match question {
            Ok(text) => State::Asking {
                text: ScrollText::new(match self.left_out.as_str() {
                    "" => text,
                    left_out => format!("{left_out}\n{text}"),
                }),
                drawn: false,
                listens: false,
                end_seen: false,
            },
            Err(why) => State::Refused(ScrollText::new(format!(
                "This cannot be done: {why}\n\nNothing was changed."
            ))),
        };
    }

    /// True once, after the question was drawn for the first time. The caller then throws away
    /// the keys that already wait: nobody pressed them with the question on the screen.
    pub fn starts_to_listen(&mut self) -> bool {
        match &mut self.state {
            State::Asking { drawn, listens, .. } if *drawn && !*listens => {
                *listens = true;
                true
            }
            _ => false,
        }
    }

    pub fn key(&mut self, code: KeyCode) -> Reply {
        let is_back = matches!(code, KeyCode::Esc | KeyCode::Left);
        let is_yes = matches!(code, KeyCode::Char('y' | 'Y'));
        let (text, yes) = match &mut self.state {
            State::Preparing if is_back => return Reply::Back,
            State::Preparing | State::Asking { listens: false, .. } => return Reply::Stay,
            State::Refused(text) => (text, Reply::Back),
            State::Asking { text, end_seen, .. } => {
                (text, if *end_seen { Reply::Yes } else { Reply::Stay })
            }
        };
        if text.key(code) {
            Reply::Stay
        } else if is_yes {
            yes
        } else {
            Reply::Back
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        let amount = report::amount(&self.chosen.items);
        let room = look::body(frame.area());
        let waits = self.saved.is_some();
        let (text, keys) = match &mut self.state {
            State::Preparing => {
                let body = look::frame(frame, look, "Review", &amount, "Esc back");
                frame.render_widget(Line::raw("Looking at what would happen..."), body);
                return;
            }
            State::Refused(text) => {
                text.fit(room);
                (text, "Esc back   Up/Down scroll".to_owned())
            }
            State::Asking {
                text,
                drawn,
                end_seen,
                ..
            } => {
                let below = text.fit(room);
                *drawn = true;
                *end_seen |= below == 0;
                let keys = if *end_seen {
                    let back = if waits {
                        "Esc: it keeps waiting"
                    } else {
                        "Esc back"
                    };
                    format!("y do it   {back}   Up/Down scroll")
                } else {
                    let lines = if below == 1 { "line" } else { "lines" };
                    let (scroll, back) = if waits {
                        ("Up/Down", "Esc: it waits")
                    } else {
                        ("Up/Down scroll", "Esc back")
                    };
                    format!("{below} more {lines} to read first   {scroll}   {back}")
                };
                (text, keys)
            }
        };
        let body = look::frame(frame, look, "Review", &amount, &keys);
        text.draw(frame, body);
    }
}
