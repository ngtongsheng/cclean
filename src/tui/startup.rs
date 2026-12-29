//! The Startup screen: what starts at sign-in. A tick means "switch this one".

use std::time::SystemTime;

use cclean::{Item, StartupEntry, StartupSource, StartupState, list_startup, startup_item};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::text::{Line, Text};

use super::clean::{draw_below, why_it_asks};
use super::look::{self, Look};
use super::review::{Chosen, Step};
use super::tick_list::{Part, Row, TickList};
use crate::cli::report;
use crate::cli::session::Session;
use crate::cli::wrap::{one_line, wrapped_to};

const BY_POLICY: &str = "Set by a policy of this PC, so cclean cannot switch it.";

/// What a reading of the startup entries gives.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    entries: Vec<StartupEntry>,
    /// What is not listed or could not be read.
    not_listed: String,
    /// The time from before the reading.
    made: SystemTime,
}

pub fn find(session: &Session) -> Found {
    let made = SystemTime::now();
    let list = list_startup(&session.roots);
    Found {
        not_listed: report::not_listed_startup(&list),
        entries: list.entries,
        made,
    }
}

pub struct Startup {
    /// Until the reading ends.
    read: Option<Box<Read>>,
}

struct Read {
    found: Found,
    list: TickList,
    /// Whether `?` shows its answer, until a key closes it.
    asked: bool,
    /// Whether Enter found nothing ticked, until the next key.
    nothing_ticked: bool,
}

impl Startup {
    pub fn new() -> Self {
        Self { read: None }
    }

    pub fn found(&mut self, found: Found) {
        let rows = found.entries.iter().map(row).collect();
        self.read = Some(Box::new(Read {
            found,
            list: TickList::new(rows),
            asked: false,
            nothing_ticked: false,
        }));
    }

    pub fn key(&mut self, code: KeyCode) -> Step {
        match &mut self.read {
            Some(read) => read.key(code),
            None if matches!(code, KeyCode::Esc | KeyCode::Left) => Step::Back,
            None => Step::Stay,
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        match &mut self.read {
            Some(read) => read.draw(frame, look),
            None => {
                let body = look::frame(frame, look, "Startup", "", "Esc back");
                frame.render_widget(Line::raw("Looking..."), body);
            }
        }
    }
}

impl Read {
    fn key(&mut self, code: KeyCode) -> Step {
        self.nothing_ticked = false;
        if std::mem::take(&mut self.asked) {
            return Step::Stay;
        }
        match code {
            KeyCode::Esc | KeyCode::Left => return Step::Back,
            KeyCode::Char('?') => self.asked = !self.found.entries.is_empty(),
            KeyCode::Enter if !self.found.entries.is_empty() => return self.review(),
            _ => {
                self.list.key(code);
                self.show_states();
            }
        }
        Step::Stay
    }

    /// A ticked row shows what the switch would do.
    fn show_states(&mut self) {
        let ticks: Vec<bool> = self.list.parts().map(|part| part.ticked).collect();
        for (index, (entry, ticked)) in self.found.entries.iter().zip(ticks).enumerate() {
            self.list.set_right(index, state(entry, ticked));
        }
    }

    fn review(&mut self) -> Step {
        let entries = self.found.entries.iter().zip(self.list.parts());
        let items: Vec<Item> = entries
            .filter(|(_, part)| part.ticked)
            .map(|(entry, _)| switch(entry))
            .collect();
        self.nothing_ticked = items.is_empty();
        if self.nothing_ticked {
            return Step::Stay;
        }
        Step::Review(Chosen {
            items,
            made: self.found.made,
            repoint_to: None,
            undo_of: None,
            not_put_back: Vec::new(),
        })
    }

    fn draw(&mut self, frame: &mut Frame, look: Look) {
        if self.asked
            && let Some(entry) = self.found.entries.get(self.list.marked())
        {
            let body = look::frame(frame, look, "Startup", "", "Any key closes this");
            let text = wrapped_to(&why(entry), usize::from(body.width));
            frame.render_widget(Text::raw(text), body);
            return;
        }
        let empty = self.found.entries.is_empty();
        let (selected, keys) = if empty {
            (String::new(), "Esc back")
        } else if self.list.can_tick() {
            let keys = "Space switch   ? why   Enter review   Esc back";
            (self.list.selected(), keys)
        } else {
            (self.list.selected(), "? why   Enter review   Esc back")
        };
        let body = look::frame(frame, look, "Startup", &selected, keys);
        let mut below = Vec::new();
        if self.nothing_ticked {
            below.push("Nothing is selected.");
        }
        below.push(&self.found.not_listed);
        let below = wrapped_to(&below.join("\n"), usize::from(body.width));
        let list = draw_below(frame, body, &Some(below.trim_end().to_owned()));
        if empty {
            frame.render_widget(Line::raw("Nothing to list starts at sign-in."), list);
        } else {
            self.list.draw(frame, list, look);
        }
    }
}

/// The item that turns `entry` the other way.
fn switch(entry: &StartupEntry) -> Item {
    startup_item(entry, other(entry.state))
}

fn other(state: StartupState) -> StartupState {
    match state {
        StartupState::On => StartupState::Off,
        StartupState::Off => StartupState::On,
    }
}

/// Of one width, so that a tick does not move the columns.
fn state(entry: &StartupEntry, ticked: bool) -> String {
    let now = entry.state.word();
    let text = if ticked {
        format!("{now} -> {}", other(entry.state).word())
    } else {
        now.to_owned()
    };
    format!("{text:<9}")
}

fn row(entry: &StartupEntry) -> Row {
    Row {
        heading: None,
        title: entry.name.clone(),
        right: state(entry, false),
        tag: if entry.admin { "admin" } else { "" },
        details: Vec::new(),
        refusal: (!entry.changeable).then(|| BY_POLICY.to_owned()),
        parts: vec![Part {
            bytes: 0,
            ticked: false,
        }],
    }
}

fn source(source: StartupSource) -> &'static str {
    match source {
        StartupSource::User => "Run list of your account",
        StartupSource::Folder => "your Startup folder",
        StartupSource::Store => "startup task of a Store app",
        StartupSource::Pc => "Run list of this PC",
        StartupSource::Pc32 => "Run list of this PC for 32-bit programs",
        StartupSource::PcFolder => "Startup folder of all users",
        StartupSource::Task => "scheduled task that runs at sign-in",
    }
}

/// The answer to `?`.
fn why(entry: &StartupEntry) -> String {
    let program = entry.program.as_ref().map_or_else(
        || "unknown".to_owned(),
        |program| one_line(&program.to_string_lossy()),
    );
    let last = if entry.changeable {
        why_it_asks(&switch(entry))
    } else {
        BY_POLICY.to_owned()
    };
    format!(
        "{}\n\nProgram: {program}\nSource: {}\n\n{last}",
        one_line(&entry.name),
        source(entry.source),
    )
}

#[cfg(all(test, windows))]
mod tests {
    use std::fs;
    use std::sync::Arc;
    use std::time::SystemTime;

    use cclean::{StartupState, find_undo, list_startup, read_run, test_key};
    use ratatui::crossterm::event::KeyCode;
    use winreg::enums::{HKEY_CURRENT_USER, RegType};
    use winreg::{RegKey, RegValue};

    use crate::tui::change;
    use crate::tui::jobs::Updates;
    use crate::tui::review::Chosen;
    use crate::tui::test_home::{Driven, TestHome};

    const SPACE: KeyCode = KeyCode::Char(' ');
    const PC_RUN: &str = r"HKLM\Software\Microsoft\Windows\CurrentVersion\Run";
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";
    const STORE: &str = r"HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

    /// A key of the test registry of this home. It goes with the home.
    fn key(home: &TestHome, path: &str) -> RegKey {
        let root = test_key(&fs::canonicalize(home.path()).unwrap());
        let path = format!(r"{root}\{path}");
        RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(path)
            .unwrap()
            .0
    }

    fn add(home: &TestHome, list: &str, name: &str) {
        key(home, list)
            .set_value(name, &format!(r"C:\Apps\{name}.exe"))
            .unwrap();
    }

    fn turn_off(home: &TestHome, name: &str) {
        let mut bytes = vec![0; 12];
        bytes[0] = 3;
        let value = RegValue {
            bytes: bytes.into(),
            vtype: RegType::REG_BINARY,
        };
        key(home, &format!(r"HKCU\{APPROVED}\Run"))
            .set_raw_value(name, &value)
            .unwrap();
    }

    fn states(home: &TestHome) -> Vec<(String, StartupState)> {
        let mut states: Vec<_> = list_startup(&home.session_with_registry().roots)
            .entries
            .into_iter()
            .map(|entry| (entry.id, entry.state))
            .collect();
        states.sort();
        states
    }

    fn open(home: &TestHome) -> Driven {
        let mut app = Driven::new(Arc::new(home.session_with_registry()));
        app.open("Startup");
        app
    }

    #[test]
    fn one_review_switches_both_ways_and_the_run_can_be_undone() {
        let home = TestHome::new();
        add(&home, "Run", "Alf");
        add(&home, "Run", "Zed");
        turn_off(&home, "Alf");
        let before = states(&home);
        let mut app = open(&home);

        // On comes first.
        assert!(app.marked().contains("Zed"));
        app.press(SPACE);
        assert!(app.marked().contains("on -> off"), "{}", app.marked());
        app.press(KeyCode::Down);
        app.press(SPACE);
        assert!(app.marked().contains("off -> on"), "{}", app.marked());
        app.yes();

        assert_eq!(
            states(&home),
            [
                ("user/Alf".to_owned(), StartupState::On),
                ("user/Zed".to_owned(), StartupState::Off),
            ]
        );
        app.press(KeyCode::Esc);
        app.open("Startup");
        assert!(app.marked().contains("Alf"), "{}", app.marked());

        let session = home.session_with_registry();
        assert_eq!(read_run(&session.state, "r1").unwrap().items.len(), 2);
        let undo = find_undo(&session.state, &session.roots, &session.place, "r1").unwrap();
        let chosen = Chosen {
            items: undo.items,
            made: SystemTime::now(),
            repoint_to: None,
            undo_of: Some("r1".to_owned()),
            not_put_back: undo.left,
        };
        let (updates, _sent) = Updates::channel();
        change::carry_out(&session, 0, &chosen, &updates);
        assert_eq!(states(&home), before);
    }

    #[test]
    fn of_two_entries_with_one_name_only_the_ticked_one_is_switched() {
        let home = TestHome::new();
        add(&home, "Run", "Twice");
        add(&home, PC_RUN, "Twice");
        let mut app = open(&home);

        while app.marked().contains("admin") {
            app.press(KeyCode::Down);
        }
        app.press(SPACE);
        app.yes();

        assert_eq!(
            states(&home),
            [
                ("pc/Twice".to_owned(), StartupState::On),
                ("user/Twice".to_owned(), StartupState::Off),
            ]
        );
    }

    #[test]
    fn what_a_policy_sets_cannot_be_ticked_and_why_names_program_and_source() {
        let home = TestHome::new();
        key(&home, &format!(r"{STORE}\Policy_abc\Task"))
            .set_value("State", &4u32)
            .unwrap();
        let mut app = open(&home);

        app.press(SPACE);
        let text = app.text();
        assert!(text.contains("[ ] Policy"), "{text}");
        assert!(text.contains("Set by a policy"), "{text}");
        assert!(text.contains("parts of Windows."), "{text}");
        app.press(KeyCode::Enter);
        assert!(app.text().contains("Nothing is selected."));
        app.press(KeyCode::Char('?'));
        let text = app.text();
        assert!(text.contains("Program: unknown"), "{text}");
        assert!(
            text.contains("Source: startup task of a Store app"),
            "{text}"
        );
    }
}
