//! The Apps screen: the installed apps of `cclean apps`, with tick boxes and a filter by name.

use std::time::SystemTime;

use cclean::{AppEntry, Item, app_item, list_apps};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::text::{Line, Text};

use super::clean::{draw_below, why_it_asks};
use super::look::{self, Look};
use super::review::{Chosen, Step};
use super::tick_list::{Part, Row, TickList};
use crate::cli::output::human_bytes;
use crate::cli::report;
use crate::cli::session::Session;
use crate::cli::wrap::{one_line, wrapped_to};

/// What a reading of the installed apps gives.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    /// The listed apps, biggest first, each with the item that removes it or why there is none.
    apps: Vec<(AppEntry, Result<Item, String>)>,
    /// How many are not listed.
    not_listed: String,
    /// The time from before the reading.
    made: SystemTime,
}

/// Lists what `cclean apps` lists, so what is left out there never gets here.
pub fn find(session: &Session) -> Result<Found, String> {
    let made = SystemTime::now();
    let entries = session.roots.apps.entries();
    let listing = list_apps(entries.map_err(|err| err.to_string())?);
    let not_listed = report::not_listed_apps(&listing);
    let item = |entry: AppEntry| {
        let item = app_item(&entry, &session.roots);
        (entry, item)
    };
    Ok(Found {
        apps: listing.apps.into_iter().map(item).collect(),
        not_listed,
        made,
    })
}

pub struct Apps {
    state: State,
}

enum State {
    Reading,
    Failed(String),
    Read(Box<Read>),
}

struct App {
    entry: AppEntry,
    item: Result<Item, String>,
    ticked: bool,
}

struct Read {
    apps: Vec<App>,
    /// The part of a name that the list is narrowed to.
    filter: String,
    /// Whether letters go into the filter.
    typing: bool,
    /// The apps that match the filter.
    list: TickList,
    /// Which app each row of the list is.
    shown: Vec<usize>,
    /// Whether `?` shows its answer, until a key closes it.
    asked: bool,
    not_listed: String,
    made: SystemTime,
    /// Whether Enter found nothing ticked, until the next key.
    nothing_ticked: bool,
}

impl Apps {
    pub fn new() -> Self {
        Self {
            state: State::Reading,
        }
    }

    pub fn found(&mut self, found: Result<Found, String>) {
        self.state = match found {
            Ok(found) => State::Read(Box::new(Read::new(found))),
            Err(why) => State::Failed(format!("The apps could not be read: {}", one_line(&why))),
        };
    }

    pub fn key(&mut self, code: KeyCode) -> Step {
        match &mut self.state {
            State::Read(read) => read.key(code),
            _ if matches!(code, KeyCode::Esc | KeyCode::Left) => Step::Back,
            _ => Step::Stay,
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        let text = match &mut self.state {
            State::Reading => "Looking...",
            State::Failed(why) => why,
            State::Read(read) => return read.draw(frame, look),
        };
        let body = look::frame(frame, look, "Apps", "", "Esc back");
        let text = wrapped_to(text, usize::from(body.width));
        frame.render_widget(Text::raw(text), body);
    }
}

impl Read {
    fn new(found: Found) -> Self {
        let app = |(entry, item)| App {
            entry,
            item,
            ticked: false,
        };
        let mut read = Self {
            apps: found.apps.into_iter().map(app).collect(),
            filter: String::new(),
            typing: false,
            list: TickList::new(Vec::new()),
            shown: Vec::new(),
            asked: false,
            not_listed: found.not_listed,
            made: found.made,
            nothing_ticked: false,
        };
        read.narrow();
        read
    }

    /// Makes the list of the apps that match the filter, with the ticks that they have.
    fn narrow(&mut self) {
        let wanted = self.filter.to_lowercase();
        let matches = |app: &App| name(&app.entry).to_lowercase().contains(&wanted);
        self.shown = (0..self.apps.len())
            .filter(|index| matches(&self.apps[*index]))
            .collect();
        let rows = self.shown.iter().map(|index| row(&self.apps[*index]));
        self.list = TickList::new(rows.collect());
    }

    fn key(&mut self, code: KeyCode) -> Step {
        self.nothing_ticked = false;
        if std::mem::take(&mut self.asked) {
            return Step::Stay;
        }
        match code {
            KeyCode::Esc if self.typing || !self.filter.is_empty() => {
                self.typing = false;
                self.filter.clear();
                self.narrow();
            }
            KeyCode::Esc => return Step::Back,
            KeyCode::Enter if self.typing => self.typing = false,
            KeyCode::Char(letter) if self.typing => {
                self.filter.push(letter);
                self.narrow();
            }
            KeyCode::Backspace if self.typing => {
                self.typing = self.filter.pop().is_some();
                self.narrow();
            }
            KeyCode::Left if !self.typing => return Step::Back,
            KeyCode::Char('/') => self.typing = true,
            KeyCode::Char('?') => self.asked = !self.shown.is_empty(),
            KeyCode::Enter => return self.review(),
            _ => {
                self.list.key(code);
                for (index, part) in self.shown.iter().zip(self.list.parts()) {
                    self.apps[*index].ticked = part.ticked;
                }
            }
        }
        Step::Stay
    }

    /// To the review of all that is ticked, also of what the filter hides.
    fn review(&mut self) -> Step {
        let ticked = self.apps.iter().filter(|app| app.ticked);
        let items: Vec<Item> = ticked
            .filter_map(|app| app.item.as_ref().ok().cloned())
            .collect();
        self.nothing_ticked = items.is_empty();
        if self.nothing_ticked {
            return Step::Stay;
        }
        Step::Review(Chosen {
            items,
            made: self.made,
            repoint_to: None,
            undo_of: None,
            not_put_back: Vec::new(),
        })
    }

    fn draw(&mut self, frame: &mut Frame, look: Look) {
        let marked = self.shown.get(self.list.marked());
        if self.asked
            && let Some(app) = marked.and_then(|index| self.apps.get(*index))
        {
            let body = look::frame(frame, look, "Apps", "", "Any key closes this");
            let text = wrapped_to(&why(app), usize::from(body.width));
            frame.render_widget(Text::raw(text), body);
            return;
        }
        let keys = if self.typing {
            "Type to filter   Enter keep it   Esc clear"
        } else if self.shown.is_empty() {
            "/ filter   Enter review   Esc back"
        } else if self.list.can_tick() {
            "Space select   / filter   ? why   Enter review   Esc back"
        } else {
            "/ filter   ? why   Enter review   Esc back"
        };
        // Also counts the ticks that the filter hides.
        let selected = TickList::new(self.apps.iter().map(row).collect()).selected();
        let body = look::frame(frame, look, "Apps", &selected, keys);

        let mut below = Vec::new();
        if self.typing || !self.filter.is_empty() {
            below.push(format!("Filter: {}", self.filter));
        }
        if self.nothing_ticked {
            below.push("Nothing is selected.".to_owned());
        }
        below.push(self.not_listed.clone());
        let below = wrapped_to(&below.join("\n"), usize::from(body.width));
        let list = draw_below(frame, body, &Some(below.trim_end().to_owned()));

        if !self.shown.is_empty() {
            self.list.draw(frame, list, look);
            return;
        }
        let empty = if self.apps.is_empty() {
            "No apps to list."
        } else {
            "No listed app has that in its name."
        };
        frame.render_widget(Line::raw(empty), list);
    }
}

fn name(entry: &AppEntry) -> &str {
    entry.name.as_deref().unwrap_or_default()
}

fn size(entry: &AppEntry) -> String {
    entry
        .bytes
        .map_or_else(|| "unknown".to_owned(), human_bytes)
}

fn row(app: &App) -> Row {
    Row {
        heading: None,
        title: name(&app.entry).to_owned(),
        right: size(&app.entry),
        tag: "",
        details: Vec::new(),
        refusal: app.item.as_ref().err().cloned(),
        parts: vec![Part {
            bytes: app.entry.bytes.unwrap_or(0),
            ticked: app.ticked,
        }],
    }
}

/// The answer to `?`.
fn why(app: &App) -> String {
    let known = |text: Option<&str>| one_line(text.unwrap_or("unknown"));
    let entry = &app.entry;
    let folder = entry.folder.as_ref().map(|folder| folder.to_string_lossy());
    let last = match &app.item {
        Ok(item) => why_it_asks(item),
        Err(why) => format!("{}\nRemoving an app cannot be undone.", one_line(why)),
    };
    format!(
        "{}\n\nPublisher: {}\nVersion: {}\nFolder: {}\n\n{last}",
        one_line(name(entry)),
        known(entry.publisher.as_deref()),
        known(entry.version.as_deref()),
        known(folder.as_deref()),
    )
}

#[cfg(all(test, windows))]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;

    use cclean::test_key;
    use ratatui::crossterm::event::KeyCode;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use crate::tui::test_home::{Driven, TestHome, flowed};

    const SPACE: KeyCode = KeyCode::Char(' ');

    /// A key of the test registry of this home. It goes with the home.
    fn key(home: &TestHome, path: &str) -> RegKey {
        let root = test_key(&fs::canonicalize(home.path()).unwrap());
        let path = format!(r"{root}\{path}");
        RegKey::predef(HKEY_CURRENT_USER)
            .create_subkey(path)
            .unwrap()
            .0
    }

    fn add(home: &TestHome, app: &str, texts: &[(&str, &str)]) {
        let key = key(home, &format!(r"user\{app}"));
        for (value, text) in texts {
            key.set_value(value, text).unwrap();
        }
    }

    /// An app with its uninstaller and a file in its folder.
    fn install(home: &TestHome, name: &str) -> PathBuf {
        let program = home.local(&format!("Programs/{name}/un.exe"), 10);
        let folder = program.parent().unwrap().to_path_buf();
        home.local(&format!("Programs/{name}/data.bin"), 100);
        add(
            home,
            name,
            &[
                ("DisplayName", name),
                ("DisplayVersion", "1.2"),
                ("Publisher", "Makers"),
                ("InstallLocation", folder.to_str().unwrap()),
                ("UninstallString", &format!("\"{}\" /S", program.display())),
            ],
        );
        folder
    }

    fn stand_in(home: &TestHome, lines: &str) {
        let folder = home.path().join("stand-ins");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("uninstall.txt"), lines).unwrap();
    }

    fn open(home: &TestHome) -> Driven {
        let mut app = Driven::new(Arc::new(home.session_with_registry()));
        app.open("Apps");
        app
    }

    fn typed(app: &mut Driven, text: &str) {
        for letter in text.chars() {
            app.press(KeyCode::Char(letter));
        }
    }

    #[test]
    fn a_yes_removes_the_ticked_app_and_its_leftovers_are_picked_one_by_one() {
        let home = TestHome::new();
        let folder = install(&home, "Tool");
        let other = install(&home, "Other");
        stand_in(&home, "user/Tool=done\n");
        let run = key(&home, "Run");
        let command = format!("\"{}\"", folder.join("un.exe").display());
        run.set_value("Tool", &command).unwrap();
        let mut app = open(&home);

        let text = app.text();
        assert!(text.contains("nothing selected yet"), "{text}");
        assert!(!text.contains("[x]"), "{text}");
        typed(&mut app, "/too");
        app.press(KeyCode::Enter);
        app.press(SPACE);
        app.yes();

        let text = app.text();
        assert!(text.contains("Removed: Tool."), "{text}");
        assert!(text.contains("l leftovers"), "{text}");
        // What a real uninstaller takes with it.
        fs::remove_file(folder.join("un.exe")).unwrap();

        app.press(KeyCode::Char('l'));
        let text = app.text();
        assert!(text.contains("nothing selected yet"), "{text}");
        assert!(!text.contains("Temp files"), "{text}");
        app.press(KeyCode::Right);
        let text = app.text_at(200, 24);
        assert!(text.contains("Run: Tool"), "{text}");
        assert!(text.contains(r"Programs\Tool"), "{text}");
        assert!(!text.contains("[x]"), "{text}");

        while !app.marked().contains("Run: Tool") {
            app.press(KeyCode::Down);
        }
        app.press(SPACE);
        app.yes();
        assert!(run.get_value::<String, _>("Tool").is_err());
        assert!(folder.join("data.bin").exists());
        assert!(other.join("data.bin").exists());

        app.press(KeyCode::Esc);
        app.open("Apps");
        let text = app.text();
        assert!(text.contains("Other"), "{text}");
        assert!(!text.contains("Tool"), "{text}");
    }

    #[test]
    fn an_app_that_stays_is_failed_and_has_no_way_to_leftovers() {
        let home = TestHome::new();
        install(&home, "Tool");
        stand_in(&home, "user/Tool=stays\n");
        let mut app = open(&home);

        app.press(SPACE);
        app.yes();

        let text = app.text();
        assert!(text.to_lowercase().contains("failed"), "{text}");
        assert!(!text.contains("leftovers"), "{text}");
        app.press(KeyCode::Char('l'));
        assert!(app.text().contains("Result"));
        app.press(KeyCode::Esc);
        app.open("Apps");
        assert!(app.text().contains("Tool"));
    }

    #[test]
    fn nothing_left_behind_is_one_sentence() {
        let home = TestHome::new();
        let folder = install(&home, "Tool");
        stand_in(&home, "user/Tool=done\n");
        let mut app = open(&home);
        app.press(SPACE);
        app.yes();
        fs::remove_dir_all(folder).unwrap();

        app.press(KeyCode::Char('l'));
        let text = app.text();
        assert!(
            text.contains("The removed apps left nothing behind."),
            "{text}"
        );
        app.press(KeyCode::Esc);
        assert!(app.text().contains("q quit"));
    }

    #[test]
    fn the_filter_narrows_the_list_and_keeps_the_ticks() {
        let home = TestHome::new();
        install(&home, "Alpha");
        install(&home, "Beta Tool");
        add(
            &home,
            "Broken",
            &[
                ("DisplayName", "Broken"),
                ("UninstallString", r"C:\No\un.exe"),
            ],
        );
        let mut app = open(&home);

        typed(&mut app, "/ALPHA");
        app.press(KeyCode::Enter);
        app.press(SPACE);
        app.press(KeyCode::Esc);
        typed(&mut app, "/a t");
        let text = app.text();
        assert!(text.contains("Beta Tool"), "{text}");
        assert!(!text.contains("Alpha"), "{text}");
        assert!(text.contains("1 selected"), "{text}");
        app.press(KeyCode::Esc);
        assert!(app.text().contains("[x] Alpha"));

        typed(&mut app, "/bro");
        app.press(KeyCode::Enter);
        app.press(SPACE);
        let text = app.text();
        assert!(text.contains("[ ] Broken"), "{text}");
        assert!(text.contains("unknown"), "{text}");
        assert!(text.contains("cannot start"), "{text}");
        assert!(text.contains("1 selected"), "{text}");

        app.press(KeyCode::Esc);
        app.press(KeyCode::Home);
        app.press(KeyCode::Char('?'));
        let text = flowed(&app.text());
        for part in ["Publisher: ", "Version: ", "Folder: ", "cannot be undone"] {
            assert!(text.contains(part), "{part}: {text}");
        }
        app.press(SPACE);
        app.press(KeyCode::Esc);
        assert!(app.text().contains("q quit"));
    }

    #[test]
    fn an_entertainment_app_is_on_no_screen_and_is_counted() {
        let home = TestHome::new();
        install(&home, "Tool");
        add(
            &home,
            "Steam App 3419430",
            &[
                ("DisplayName", "Bongo Cat"),
                ("UninstallString", r"C:\Apps\uninstall.exe"),
            ],
        );
        let mut app = open(&home);

        let count = "Not listed: 1 entertainment, 0 system parts and drivers.";
        let text = app.text_at(120, 24);
        assert!(text.contains(count), "{text}");
        assert!(!text.contains("Bongo"), "{text}");

        typed(&mut app, "/bongo");
        let text = app.text_at(120, 24);
        assert!(
            text.contains("No listed app has that in its name."),
            "{text}"
        );
        assert!(text.contains(count), "{text}");
        assert!(!text.contains("Bongo"), "{text}");
        app.press(KeyCode::Enter);
        app.press(SPACE);
        app.press(KeyCode::Char('?'));
        app.press(KeyCode::Enter);
        let text = app.text_at(120, 24);
        assert!(text.contains("Nothing is selected."), "{text}");
        assert!(!text.contains("Bongo"), "{text}");
    }
}
