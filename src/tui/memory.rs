//! The Memory screen: the programs of `cclean memory`, all of them, with tick boxes. It does not
//! read again by itself.

use std::time::SystemTime;

use cclean::{AppMemory, Item, MemoryList, list_memory, memory_item};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::text::{Line, Text};

use super::clean::{draw_below, why_it_asks};
use super::look::{self, Look};
use super::review::Chosen;
use super::tick_list::{Part, Row, TickList};
use crate::cli::memory;
use crate::cli::output::human_bytes;
use crate::cli::session::Session;
use crate::cli::wrap::{one_line, wrapped_to};

/// What a reading of the running programs gives.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    list: MemoryList,
    /// The time from before the reading.
    made: SystemTime,
}

pub fn find(session: &Session) -> Result<Found, String> {
    let made = SystemTime::now();
    let list = list_memory(&session.roots, &session.place).map_err(|err| err.to_string())?;
    Ok(Found { list, made })
}

/// What a key on this screen leads to.
pub enum Reply {
    Stay,
    Back,
    /// The memory is to be read again, and the ticks go.
    Again,
    Review(Chosen),
}

pub struct Memory {
    state: State,
}

enum State {
    Reading,
    Failed(String),
    Read(Box<Read>),
}

struct Read {
    found: Found,
    list: TickList,
    /// Whether `?` shows its answer, until a key closes it.
    asked: bool,
    /// Whether Enter found nothing ticked, until the next key.
    nothing_ticked: bool,
}

impl Memory {
    pub fn new() -> Self {
        Self {
            state: State::Reading,
        }
    }

    pub fn found(&mut self, found: Result<Found, String>) {
        self.state = match found {
            Ok(found) => {
                let rows = found.list.apps.iter().map(row).collect();
                State::Read(Box::new(Read {
                    found,
                    list: TickList::new(rows),
                    asked: false,
                    nothing_ticked: false,
                }))
            }
            Err(why) => State::Failed(format!("The memory could not be read: {}", one_line(&why))),
        };
    }

    pub fn key(&mut self, code: KeyCode) -> Reply {
        let is_back = matches!(code, KeyCode::Esc | KeyCode::Left);
        match &mut self.state {
            State::Read(read) => read.key(code),
            _ if is_back => Reply::Back,
            State::Failed(_) if code == KeyCode::Char('r') => Reply::Again,
            _ => Reply::Stay,
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        let (text, keys) = match &mut self.state {
            State::Reading => ("Looking...", "Esc back"),
            State::Failed(why) => (why.as_str(), "r read again   Esc back"),
            State::Read(read) => return read.draw(frame, look),
        };
        let body = look::frame(frame, look, "Memory", "", keys);
        let text = wrapped_to(text, usize::from(body.width));
        frame.render_widget(Text::raw(text), body);
    }
}

impl Read {
    fn key(&mut self, code: KeyCode) -> Reply {
        self.nothing_ticked = false;
        if std::mem::take(&mut self.asked) {
            return Reply::Stay;
        }
        match code {
            KeyCode::Esc | KeyCode::Left => return Reply::Back,
            KeyCode::Char('r') => return Reply::Again,
            KeyCode::Char('?') => self.asked = !self.found.list.apps.is_empty(),
            KeyCode::Enter if !self.found.list.apps.is_empty() => return self.review(),
            _ => self.list.key(code),
        }
        Reply::Stay
    }

    fn review(&mut self) -> Reply {
        let apps = self.found.list.apps.iter().zip(self.list.parts());
        let items: Vec<Item> = apps
            .filter(|(_, part)| part.ticked)
            .map(|(app, _)| memory_item(app))
            .collect();
        self.nothing_ticked = items.is_empty();
        if self.nothing_ticked {
            return Reply::Stay;
        }
        Reply::Review(Chosen {
            items,
            made: self.found.made,
            repoint_to: None,
            undo_of: None,
            not_put_back: Vec::new(),
        })
    }

    fn draw(&mut self, frame: &mut Frame, look: Look) {
        let apps = &self.found.list.apps;
        if self.asked
            && let Some(app) = apps.get(self.list.marked())
        {
            let body = look::frame(frame, look, "Memory", "", "Any key closes this");
            let text = wrapped_to(&why(app), usize::from(body.width));
            frame.render_widget(Text::raw(text), body);
            return;
        }
        let list = &self.found.list;
        let used = list.total_bytes.saturating_sub(list.available_bytes);
        let in_use = format!(
            "{} of {} in use",
            human_bytes(used),
            human_bytes(list.total_bytes)
        );
        let keys = if apps.is_empty() {
            "r read again   Esc back"
        } else if self.list.can_tick() {
            "Space select   ? why   r read again   Enter review   Esc back"
        } else {
            "? why   r read again   Enter review   Esc back"
        };
        let body = look::frame(frame, look, "Memory", &in_use, keys);
        let mut below = Vec::new();
        if self.nothing_ticked {
            below.push("Nothing is selected.".to_owned());
        } else if !apps.is_empty() {
            below.push(self.list.selected());
        }
        below.push(memory::not_listed(list));
        let below = wrapped_to(&below.join("\n"), usize::from(body.width));
        let area = draw_below(frame, body, &Some(below.trim_end().to_owned()));
        if apps.is_empty() {
            frame.render_widget(Line::raw("No programs to list."), area);
        } else {
            self.list.draw(frame, area, look);
        }
    }
}

fn processes(count: usize) -> String {
    match count {
        1 => "1 process".to_owned(),
        count => format!("{count} processes"),
    }
}

fn refusal(app: &AppMemory) -> Option<String> {
    app.why_not
        .map(|why| format!("It {}, so cclean does not close it.", memory::why_not(why)))
}

fn row(app: &AppMemory) -> Row {
    Row {
        heading: None,
        title: app.name.clone(),
        right: format!(
            "{}  {:>9}",
            processes(app.processes),
            human_bytes(app.bytes)
        ),
        tag: "",
        details: Vec::new(),
        refusal: refusal(app),
        parts: vec![Part {
            bytes: app.bytes,
            ticked: false,
        }],
    }
}

/// The answer to `?`. The program tells two of one name apart.
fn why(app: &AppMemory) -> String {
    let last = refusal(app).unwrap_or_else(|| why_it_asks(&memory_item(app)));
    format!(
        "{}\n\nProgram: {}\nMemory: {}, {}\n\n{last}",
        one_line(&app.name),
        one_line(&app.id),
        human_bytes(app.bytes),
        processes(app.processes),
    )
}

#[cfg(all(test, windows))]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use cclean::{ItemResult, read_run};
    use ratatui::crossterm::event::KeyCode;

    use crate::tui::test_home::{Driven, TestHome};

    const SPACE: KeyCode = KeyCode::Char(' ');

    fn stand_in(home: &TestHome, name: &str, lines: &[&str]) {
        let folder = home.path().join("stand-ins");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(name), lines.join("\n")).unwrap();
    }

    /// The commands that were written down instead of started.
    fn started(home: &TestHome) -> String {
        fs::read_to_string(home.path().join("stand-ins/started.txt")).unwrap_or_default()
    }

    fn open(home: &TestHome) -> Driven {
        let mut app = Driven::new(Arc::new(home.session()));
        app.open("Memory");
        app
    }

    #[test]
    fn closing_one_program_asks_only_its_processes() {
        let home = TestHome::new();
        stand_in(
            &home,
            "processes.txt",
            &[
                r"10|0|C:\Apps\note.exe|2048",
                r"11|10|C:\Apps\note.exe|1024",
                r"12|0|C:\Apps\other.exe|1",
            ],
        );
        let mut app = open(&home);

        let text = app.text();
        assert!(text.contains(" in use"), "{text}");
        assert!(text.contains("2 processes     3.0 KB"), "{text}");
        assert!(text.contains("whose file is unknown"), "{text}");
        app.press(SPACE);
        app.yes();

        assert_eq!(started(&home), "System32\\taskkill.exe /PID 10 /PID 11\n");
        let text = app.text();
        assert!(text.contains("Closed: "), "{text}");
    }

    #[test]
    fn a_model_and_a_terminal_cannot_be_ticked() {
        let home = TestHome::new();
        stand_in(
            &home,
            "processes.txt",
            &[
                r"1|0|C:\AI\llama-server.exe|2048",
                r"2|0|C:\Apps\WindowsTerminal.exe|1024",
            ],
        );
        let mut app = open(&home);

        for why in ["runs an AI model", "a terminal or an agent"] {
            app.press(SPACE);
            let text = app.text();
            assert!(!text.contains("[x]"), "{text}");
            assert!(text.contains(why), "{text}");
            app.press(KeyCode::Down);
        }
        app.press(KeyCode::Enter);
        assert!(app.text().contains("Nothing is selected."));
    }

    #[test]
    fn a_program_that_stays_is_shown_as_failed() {
        let home = TestHome::new();
        stand_in(&home, "processes.txt", &[r"10|0|C:\Apps\note.exe|1|stays"]);
        let mut app = open(&home);

        app.press(SPACE);
        app.yes();

        let text = app.text();
        assert!(text.contains("Failed: "), "{text}");
        let run = read_run(&home.session().state, "r1").unwrap();
        assert_eq!(run.items[0].result, ItemResult::Failed);
    }

    #[test]
    fn r_reads_the_memory_again_and_the_ticks_go() {
        let home = TestHome::new();
        stand_in(&home, "processes.txt", &[r"10|0|C:\Apps\note.exe|1"]);
        let mut app = open(&home);
        app.press(SPACE);
        assert!(app.text().contains("[x] note"));

        stand_in(&home, "processes.txt", &[r"10|0|C:\Apps\late.exe|1"]);
        assert!(app.text().contains("note"), "no live view");
        app.press(KeyCode::Char('r'));

        let text = app.text();
        assert!(text.contains("[ ] late"), "{text}");
        assert!(!text.contains("note"), "{text}");
        app.press(KeyCode::Esc);
        assert!(app.text().contains("q quit"));
    }
}
