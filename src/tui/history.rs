//! The History screen: the questions that wait for a yes, the runs, and one run with its undo.

use std::time::{SystemTime, UNIX_EPOCH};

use cclean::{Plan, Run, UndoError, find_undo, history, waiting_plans};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::style::Style;
use ratatui::text::Line;

use super::look::{self, Look};
use super::review::{Chosen, Saved};
use super::scroll::ScrollText;
use crate::cli::output::human_bytes;
use crate::cli::session::Session;
use crate::cli::style::Paint;
use crate::cli::wrap::one_line;
use crate::cli::{apply, report};

/// What a reading of the state folder gives.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    waiting: Vec<Plan>,
    /// Newest first.
    runs: Vec<Run>,
    unreadable: usize,
    /// The time of the reading, to say how long ago a run was.
    now_ms: u64,
}

/// A saved plan that waits, as it is shown to a person now.
#[derive(Debug, PartialEq, Eq)]
pub struct Question {
    pub chosen: Chosen,
    pub saved: Saved,
    pub text: String,
}

pub fn find(session: &Session) -> Result<Found, String> {
    let now = SystemTime::now();
    let found = history(&session.state).map_err(|err| err.to_string())?;
    let waiting = waiting_plans(&session.state, now).map_err(|err| err.to_string())?;
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    Ok(Found {
        waiting,
        runs: found.runs,
        unreadable: found.unreadable.len(),
        now_ms: u64::try_from(since.as_millis()).unwrap_or(u64::MAX),
    })
}

pub fn question(session: &Session, plan: &str) -> Result<Question, String> {
    let made = SystemTime::now();
    let (text, hash, read) = apply::question(session, plan, false, Paint::none())
        .map_err(|err| err.message().to_owned())?;
    Ok(Question {
        chosen: Chosen {
            items: read.items,
            made,
            repoint_to: None,
            undo_of: read.undo_of,
            not_put_back: Vec::new(),
        },
        saved: Saved {
            plan: read.plan,
            hash,
        },
        text,
    })
}

/// What of a run can be put back, or why nothing can. Saves nothing.
pub fn undo(session: &Session, run: &str) -> Result<Chosen, String> {
    let made = SystemTime::now();
    let undo = find_undo(&session.state, &session.roots, &session.place, run)
        .map_err(|err| why_not(&err))?;
    Ok(Chosen {
        items: undo.items,
        made,
        repoint_to: None,
        undo_of: Some(run.to_owned()),
        not_put_back: undo.left,
    })
}

/// The sentence of the error, with a row of the menu where it names a command.
fn why_not(err: &UndoError) -> String {
    let text = match err {
        UndoError::IsUndo { run, again, .. } if !again.is_empty() => {
            let again: Vec<String> = again.iter().map(|again| in_menu(again)).collect();
            format!("run {run} is itself an undo; {}", again.join("; "))
        }
        _ => err.to_string(),
    };
    one_line(&text)
}

/// "`cclean debloat x` turns off ..." becomes "Debloat in the menu turns off ...".
fn in_menu(again: &str) -> String {
    let parts = again
        .strip_prefix("`cclean ")
        .and_then(|rest| rest.split_once("` "));
    match parts {
        Some((command, what)) => {
            let row = if command.starts_with("debloat") {
                "Debloat"
            } else {
                "Startup"
            };
            format!("{row} in the menu {what}")
        }
        None => again.to_owned(),
    }
}

/// The zone of the PC is not in `std`, so a run is dated by how long ago it was.
fn ago(then_ms: u64, now_ms: u64) -> String {
    let minutes = now_ms.saturating_sub(then_ms) / 60_000;
    let (count, unit) = match minutes {
        0 => return "just now".to_owned(),
        1..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{s} ago")
}

/// What a key on the list leads to.
pub enum Reply {
    Stay,
    Back,
    /// The id of a waiting plan.
    Question(String),
    Run(Box<RunShown>),
}

pub struct History {
    /// Until the reading ends.
    read: Option<Result<List, ScrollText>>,
}

struct List {
    found: Found,
    /// Counts the waiting questions first, then the runs.
    marked: usize,
    /// The first line that is shown.
    top: usize,
}

impl History {
    pub fn new() -> Self {
        Self { read: None }
    }

    pub fn found(&mut self, found: Result<Found, String>) {
        self.read = Some(match found {
            Ok(found) => Ok(List {
                found,
                marked: 0,
                top: 0,
            }),
            Err(why) => Err(ScrollText::new(format!("Could not be read: {why}"))),
        });
    }

    pub fn key(&mut self, code: KeyCode) -> Reply {
        if matches!(code, KeyCode::Esc | KeyCode::Left) {
            return Reply::Back;
        }
        match &mut self.read {
            Some(Ok(list)) => list.key(code),
            Some(Err(text)) => {
                text.key(code);
                Reply::Stay
            }
            None => Reply::Stay,
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        match &mut self.read {
            Some(Ok(list)) => list.draw(frame, look),
            Some(Err(text)) => {
                text.fit(look::body(frame.area()));
                let body = look::frame(frame, look, "History", "", "Esc back");
                text.draw(frame, body);
            }
            None => {
                let body = look::frame(frame, look, "History", "", "Esc back");
                frame.render_widget(Line::raw("Looking..."), body);
            }
        }
    }
}

impl List {
    fn rows(&self) -> usize {
        self.found.waiting.len() + self.found.runs.len()
    }

    fn key(&mut self, code: KeyCode) -> Reply {
        let last = self.rows().saturating_sub(1);
        match code {
            KeyCode::Up => self.marked = self.marked.saturating_sub(1),
            KeyCode::Down => self.marked = last.min(self.marked + 1),
            KeyCode::PageUp => self.marked = self.marked.saturating_sub(10),
            KeyCode::PageDown => self.marked = last.min(self.marked + 10),
            KeyCode::Home => self.marked = 0,
            KeyCode::End => self.marked = last,
            KeyCode::Enter | KeyCode::Right => return self.open(),
            _ => {}
        }
        Reply::Stay
    }

    fn open(&self) -> Reply {
        let waiting = &self.found.waiting;
        if let Some(plan) = waiting.get(self.marked) {
            return Reply::Question(plan.plan.clone());
        }
        match self.found.runs.get(self.marked - waiting.len()) {
            Some(run) => Reply::Run(Box::new(RunShown::new(run))),
            None => Reply::Stay,
        }
    }

    /// Each line, with the number of its row when it can be marked.
    fn lines(&self) -> Vec<(Option<usize>, String)> {
        let mut lines = Vec::new();
        if !self.found.waiting.is_empty() {
            lines.push((None, "Waits for your yes".to_owned()));
        }
        for (row, plan) in self.found.waiting.iter().enumerate() {
            let what = if plan.undo_of.is_some() {
                "put back "
            } else {
                ""
            };
            let amount = report::amount(&plan.items);
            lines.push((Some(row), format!("{:<6}{what}{amount}", plan.plan)));
        }
        let heading = if self.found.runs.is_empty() {
            "No runs yet."
        } else {
            "Runs"
        };
        lines.push((None, heading.to_owned()));
        for (index, run) in self.found.runs.iter().enumerate() {
            let freed = if report::is_about_space(run) {
                human_bytes(run.freed_bytes)
            } else {
                String::new()
            };
            let undo = if run.undo_of.is_some() { "   undo" } else { "" };
            let text = format!(
                "{:<6}{:<16}{:<11}{freed:>9}{undo}",
                run.run,
                ago(run.started_at_ms, self.found.now_ms),
                report::state(run.state),
            );
            lines.push((Some(self.found.waiting.len() + index), text));
        }
        match self.found.unreadable {
            0 => {}
            1 => lines.push((None, "1 run could not be read.".to_owned())),
            count => lines.push((None, format!("{count} runs could not be read."))),
        }
        lines
    }

    fn draw(&mut self, frame: &mut Frame, look: Look) {
        let keys = if self.rows() == 0 {
            "Esc back"
        } else {
            "Up/Down move   Enter open   Esc back"
        };
        let body = look::frame(frame, look, "History", "", keys);
        let lines = self.lines();
        let height = usize::from(body.height);
        let marked = lines
            .iter()
            .position(|(row, _)| *row == Some(self.marked))
            .unwrap_or(0);
        self.top = self.top.clamp((marked + 1).saturating_sub(height), marked);
        // What is above the first row and below the last one is reached with it.
        if self.marked == 0 {
            self.top = 0;
        } else if self.marked + 1 == self.rows() {
            self.top = lines.len().saturating_sub(height).min(marked);
        }
        for ((row, text), area) in lines.iter().skip(self.top).zip(body.rows()) {
            let (text, style) = match row {
                Some(row) if *row == self.marked => (format!("> {text}"), look.marked()),
                Some(_) => (format!("  {text}"), Style::new()),
                None => (text.clone(), look.heading()),
            };
            frame.render_widget(Line::styled(text, style), area);
        }
    }
}

/// What a key on one run leads to.
pub enum RunReply {
    Stay,
    Back,
    /// The id of the run.
    Undo(String),
}

/// The text of one run.
pub struct RunShown {
    run: String,
    text: String,
    view: ScrollText,
    /// While it is looked what can be put back.
    looking: bool,
}

impl RunShown {
    fn new(run: &Run) -> Self {
        let text = report::run(run, false, Paint::none());
        Self {
            run: run.run.clone(),
            view: ScrollText::new(text.clone()),
            text,
            looking: false,
        }
    }

    pub fn key(&mut self, code: KeyCode) -> RunReply {
        if matches!(code, KeyCode::Esc | KeyCode::Left) {
            return RunReply::Back;
        }
        if !self.view.key(code) && !self.looking && matches!(code, KeyCode::Char('u' | 'U')) {
            self.looking = true;
            return RunReply::Undo(self.run.clone());
        }
        RunReply::Stay
    }

    /// The review takes over.
    pub fn looked(&mut self) {
        self.looking = false;
    }

    /// Says above the text why nothing can be put back.
    pub fn refused(&mut self, why: &str) {
        self.looking = false;
        self.view = ScrollText::new(format!("{why}\n\n{}", self.text));
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        let title = format!("Run {}", self.run);
        self.view.fit(look::body(frame.area()));
        let keys = if self.looking {
            "Looking at what can be put back...   Esc back"
        } else {
            "u undo   Up/Down scroll   Esc back"
        };
        let body = look::frame(frame, look, &title, "", keys);
        self.view.draw(frame, body);
    }
}

#[cfg(test)]
mod tests {
    use super::{ago, in_menu};

    #[test]
    fn how_long_ago_is_counted_in_the_largest_unit() {
        let minute = 60_000;
        assert_eq!(ago(0, 59_999), "just now");
        assert_eq!(ago(0, minute), "1 minute ago");
        assert_eq!(ago(0, 59 * minute), "59 minutes ago");
        assert_eq!(ago(0, 120 * minute), "2 hours ago");
        assert_eq!(ago(0, 1440 * minute), "1 day ago");
        assert_eq!(ago(minute, 0), "just now");
    }

    #[test]
    fn a_command_becomes_a_row_of_the_menu() {
        assert_eq!(
            in_menu("`cclean startup off \"a\"` turns off again what it put back"),
            "Startup in the menu turns off again what it put back"
        );
    }
}

#[cfg(all(test, windows))]
mod flows {
    use std::fs;
    use std::sync::Arc;
    use std::time::SystemTime;

    use cclean::{
        QuestionState, SettingsListing, list_settings, make_ticket, question_state, save_plan,
    };
    use ratatui::crossterm::event::KeyCode;

    use crate::cli::debloat::selection;
    use crate::tui::test_home::{Driven, TestHome, set_age};

    fn app(home: &TestHome) -> Driven {
        Driven::new(Arc::new(home.session_with_registry()))
    }

    fn settings(home: &TestHome) -> SettingsListing {
        list_settings(&home.session_with_registry().roots.settings())
    }

    fn plans(home: &TestHome) -> usize {
        let folder = home.session().state.path().join("plans");
        fs::read_dir(folder).map_or(0, Iterator::count)
    }

    /// A plan about one setting that a person was asked about.
    fn waiting(home: &TestHome) -> String {
        let session = home.session_with_registry();
        let now = SystemTime::now();
        let ids = ["advertising-id".to_owned()];
        let items = selection(&ids, &session).unwrap().items;
        let plan = save_plan(&session.state, items, None, now).unwrap();
        make_ticket(&session.state, &plan.plan, now).unwrap();
        plan.plan
    }

    fn state(home: &TestHome, plan: &str) -> Option<QuestionState> {
        question_state(&home.session().state, plan, SystemTime::now()).unwrap()
    }

    #[test]
    fn a_setting_that_was_turned_off_comes_back_with_u_and_y() {
        let home = TestHome::new();
        let before = settings(&home);
        let mut app = app(&home);
        app.open("Debloat");
        app.press(KeyCode::Char(' '));
        app.yes();
        assert_ne!(settings(&home), before);
        app.press(KeyCode::Esc);

        app.open("History");
        app.press(KeyCode::Enter);
        let text = app.text();
        assert!(text.starts_with("Run r1"), "{text}");
        app.press(KeyCode::Char('u'));
        let review = app.text();
        assert!(review.contains("Put back: "), "{review}");
        app.agree();
        assert_eq!(settings(&home), before);
        app.press(KeyCode::Esc);

        app.open("History");
        let marked = app.marked();
        assert!(marked.starts_with("> r2 "), "{marked}");
        assert!(marked.ends_with("undo"), "{marked}");
        app.press(KeyCode::Enter);
        app.press(KeyCode::Char('u'));
        let text = app.text();
        assert!(text.contains("is itself an undo"), "{text}");
        assert!(text.contains("Debloat in the menu"), "{text}");
        assert!(!text.contains("cclean debloat"), "{text}");
    }

    #[test]
    fn a_run_that_only_deleted_says_so_and_saves_no_plan() {
        let home = TestHome::new();
        set_age(&home.local("Temp/a.tmp", 100), 1);
        let mut app = app(&home);
        app.open("Clean");
        app.yes();
        app.press(KeyCode::Esc);
        let saved = plans(&home);

        app.open("History");
        app.press(KeyCode::Enter);
        app.press(KeyCode::Char('u'));
        let text = app.text();
        assert!(text.contains("only deleted files"), "{text}");
        assert!(text.starts_with("Run r1"), "{text}");
        assert_eq!(plans(&home), saved);
    }

    #[test]
    fn a_waiting_plan_stays_after_esc_and_is_applied_after_y() {
        let home = TestHome::new();
        let before = settings(&home);
        let plan = waiting(&home);
        let mut app = app(&home);
        app.open("History");
        let text = app.text();
        assert!(text.contains("Waits for your yes"), "{text}");

        app.press(KeyCode::Enter);
        let review = app.text();
        assert!(review.contains("Esc: it"), "{review}");
        app.listen();
        app.press(KeyCode::Esc);
        assert!(app.marked().starts_with(&format!("> {plan} ")));
        assert_eq!(state(&home, &plan), Some(QuestionState::Waiting));
        assert_eq!(settings(&home), before);

        app.press(KeyCode::Enter);
        app.agree();
        assert!(matches!(
            state(&home, &plan),
            Some(QuestionState::Yes { .. })
        ));
        assert_ne!(settings(&home), before);
    }

    #[test]
    fn a_plan_that_changed_on_the_screen_is_refused() {
        let home = TestHome::new();
        let before = settings(&home);
        let plan = waiting(&home);
        let mut app = app(&home);
        app.open("History");
        app.press(KeyCode::Enter);

        let folder = home.session().state.path().join("plans");
        let file = folder.join(format!("{plan}.json"));
        let mut saved: serde_json::Value =
            serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        saved["repoint_to"] = "other".into();
        fs::write(&file, serde_json::to_vec(&saved).unwrap()).unwrap();
        app.agree();

        let text = app.text();
        assert!(text.contains("Nothing was changed."), "{text}");
        assert_eq!(settings(&home), before);
    }

    #[test]
    fn a_run_that_cannot_be_read_is_counted() {
        let home = TestHome::new();
        let folder = home.session().state.path().join("runs");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("r1.json"), "{").unwrap();
        let mut app = app(&home);
        app.open("History");
        let text = app.text();
        assert!(text.contains("No runs yet."), "{text}");
        assert!(text.contains("1 run could not be read."), "{text}");
    }
}
