//! The Explore screen: what fills a folder, to walk through. One reading gives the sizes of all
//! folders below the start; the files of a folder are listed when it is opened.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use cclean::{EntryKind, FolderEntry, FolderSizes, list_folder, start_folder};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::text::Text;

use super::clean::draw_below;
use super::jobs::{Answer, Updates};
use super::look::{self, Look};
use super::tick_list::{Part, Row, TickList, cut_middle};
use crate::cli::explore::{entry_name, refused, unread, unreadable};
use crate::cli::output::human_bytes;
use crate::cli::wrap::{one_line, wrapped_to};

/// The time between two words on how far a reading is.
const PAUSE: Duration = Duration::from_millis(100);

/// Reads the sizes of all below `start` and says on the way how far it is.
pub fn read(start: &Path, reading: u64, updates: &Updates) -> Answer {
    let told: Mutex<Option<Instant>> = Mutex::new(None);
    let sizes = FolderSizes::read_telling(start, &|folders, bytes| {
        // Another thread that is telling is enough.
        let Ok(mut told) = told.try_lock() else {
            return;
        };
        if told.is_some_and(|last| last.elapsed() < PAUSE) {
            return;
        }
        *told = Some(Instant::now());
        let noun = if folders == 1 { "folder" } else { "folders" };
        let line = format!("Looking: {folders} {noun} read, {}", human_bytes(bytes));
        updates.send(Answer::Looking { reading, line });
    });
    Answer::Explored { reading, sizes }
}

/// What a key on this screen leads to.
pub enum Reply {
    Stay,
    Back,
    /// All below this folder is to be read.
    Read(PathBuf),
}

pub struct Explore {
    /// The folder that was read with all below it.
    start: PathBuf,
    state: State,
}

enum State {
    Reading {
        line: String,
        /// The folder to show after the reading, and the entry for the cursor.
        open: PathBuf,
        mark: Option<PathBuf>,
    },
    Failed(String),
    Read(Box<Open>),
}

/// The folder that is shown.
struct Open {
    sizes: FolderSizes,
    folder: PathBuf,
    entries: Vec<FolderEntry>,
    list: TickList,
    /// Why the last key opened nothing, until the next one.
    said: Option<String>,
}

impl Explore {
    pub fn new(start: PathBuf) -> Self {
        let state = reading(start.clone(), None);
        Self { start, state }
    }

    pub fn looking(&mut self, now: String) {
        if let State::Reading { line, .. } = &mut self.state {
            *line = now;
        }
    }

    pub fn explored(&mut self, sizes: FolderSizes) {
        let State::Reading { open, mark, .. } = &self.state else {
            return;
        };
        // The folder that was open may be gone; the start folder then takes its place.
        let shown = entries(open, &sizes)
            .map(|entries| (open.clone(), entries))
            .or_else(|_| entries(&self.start, &sizes).map(|entries| (self.start.clone(), entries)));
        self.state = match shown {
            Ok((folder, entries)) => {
                let list = list(&entries, mark.as_deref());
                State::Read(Box::new(Open {
                    sizes,
                    folder,
                    entries,
                    list,
                    said: None,
                }))
            }
            Err(why) => State::Failed(why),
        };
    }

    pub fn key(&mut self, code: KeyCode) -> Reply {
        let is_back = matches!(code, KeyCode::Esc | KeyCode::Left);
        let open = match &mut self.state {
            State::Read(open) => open,
            State::Failed(_) if code == KeyCode::Char('r') => {
                return self.read_from(self.start.clone(), self.start.clone(), None);
            }
            _ if is_back => return Reply::Back,
            _ => return Reply::Stay,
        };
        open.said = None;
        match code {
            KeyCode::Esc | KeyCode::Left => return self.up(),
            KeyCode::Right => open.open_marked(),
            KeyCode::Char('r') => {
                let folder = open.folder.clone();
                let mark = open.marked().map(|entry| entry.path.clone());
                return self.read_from(self.start.clone(), folder, mark);
            }
            KeyCode::Char('u') if open.folder == self.start => return self.above(),
            // Nothing can be ticked here.
            KeyCode::Char(' ') => {}
            _ => open.list.key(code),
        }
        Reply::Stay
    }

    /// To the folder around the open one, as far as the start folder, and from there back.
    fn up(&mut self) -> Reply {
        let State::Read(open) = &mut self.state else {
            return Reply::Back;
        };
        let mut left = open.folder.clone();
        let mut why = None;
        // A folder may be gone meanwhile; then the next one around it is opened.
        while left != self.start {
            let Some(above) = left.parent().map(Path::to_path_buf) else {
                break;
            };
            match open.show(above.clone(), Some(&left)) {
                Ok(()) => {
                    open.said = why;
                    return Reply::Stay;
                }
                Err(err) => why = Some(err),
            }
            left = above;
        }
        Reply::Back
    }

    /// Reads the folder above the start folder, which becomes the start.
    fn above(&mut self) -> Reply {
        let Some(above) = self.start.parent().map(Path::to_path_buf) else {
            return Reply::Stay;
        };
        if let Err(why) = can_be_listed(&above) {
            if let State::Read(open) = &mut self.state {
                open.said = Some(why);
            }
            return Reply::Stay;
        }
        let left = self.start.clone();
        self.read_from(above.clone(), above, Some(left))
    }

    fn read_from(&mut self, start: PathBuf, open: PathBuf, mark: Option<PathBuf>) -> Reply {
        self.start = start.clone();
        self.state = reading(open, mark);
        Reply::Read(start)
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        let (folder, text, keys) = match &mut self.state {
            State::Reading { line, .. } => (&self.start, line.as_str(), "Esc back"),
            State::Failed(why) => (&self.start, why.as_str(), "r read again   Esc back"),
            State::Read(open) => return open.draw(frame, look, &self.start),
        };
        let body = look::frame(
            frame,
            look,
            &title(folder, "", frame.area().width),
            "",
            keys,
        );
        let text = wrapped_to(text, usize::from(body.width));
        frame.render_widget(Text::raw(text), body);
    }
}

impl Open {
    fn marked(&self) -> Option<&FolderEntry> {
        self.entries.get(self.list.marked())
    }

    fn marked_folder(&self) -> Option<&Path> {
        self.marked()
            .filter(|entry| entry.kind == EntryKind::Folder)
            .map(|entry| entry.path.as_path())
    }

    /// Files and links open nothing.
    fn open_marked(&mut self) {
        let Some(folder) = self.marked_folder().map(Path::to_path_buf) else {
            return;
        };
        self.said = self.show(folder, None).err();
    }

    /// Takes over another folder, or says why not and stays.
    fn show(&mut self, folder: PathBuf, mark: Option<&Path>) -> Result<(), String> {
        self.entries = entries(&folder, &self.sizes)?;
        self.list = list(&self.entries, mark);
        self.folder = folder;
        Ok(())
    }

    fn draw(&mut self, frame: &mut Frame, look: Look, start: &Path) {
        let mut keys = Vec::new();
        if self.marked_folder().is_some() {
            keys.push("Right open");
        }
        if self.folder == start && start.parent().is_some() {
            keys.push("u folder above");
        }
        keys.extend(["r read again", "Esc back"]);
        let size = human_bytes(self.entries.iter().map(|entry| entry.bytes).sum());
        let title = title(&self.folder, &size, frame.area().width);
        let body = look::frame(frame, look, &title, &size, &keys.join("   "));
        let below = [
            self.said.clone().unwrap_or_default(),
            unread(self.sizes.skipped_dirs()).trim().to_owned(),
        ]
        .join("\n");
        let below = below.trim();
        let below = (!below.is_empty()).then(|| wrapped_to(below, usize::from(body.width)));
        let area = draw_below(frame, body, &below);
        if self.entries.is_empty() {
            frame.render_widget(Text::raw("This folder is empty."), area);
        } else {
            self.list.draw(frame, area, look);
        }
    }
}

fn reading(open: PathBuf, mark: Option<PathBuf>) -> State {
    State::Reading {
        line: "Looking...".to_owned(),
        open,
        mark,
    }
}

/// The name of the screen and the folder, with room left for `size` at the end of the line.
fn title(folder: &Path, size: &str, width: u16) -> String {
    const NAME: &str = "Explore  ";
    let room = usize::from(width).saturating_sub(NAME.len() + size.len() + 2);
    let folder = one_line(&folder.to_string_lossy());
    format!("{NAME}{}", cut_middle(&folder, room))
}

/// A folder that is gone, that became a link or that cannot be read gives the reason.
fn can_be_listed(folder: &Path) -> Result<(), String> {
    start_folder(folder).map_err(|err| refused(err).message().to_owned())?;
    fs::read_dir(folder).map_err(|err| unreadable(folder, &err).message().to_owned())?;
    Ok(())
}

fn entries(folder: &Path, sizes: &FolderSizes) -> Result<Vec<FolderEntry>, String> {
    can_be_listed(folder)?;
    list_folder(folder, sizes).map_err(|err| unreadable(folder, &err).message().to_owned())
}

/// The list of a folder, with the cursor on `mark` when that is in it.
fn list(entries: &[FolderEntry], mark: Option<&Path>) -> TickList {
    let row = |entry: &FolderEntry| Row {
        heading: None,
        title: entry_name(entry, false),
        right: human_bytes(entry.bytes),
        tag: "",
        details: Vec::new(),
        refusal: None,
        parts: vec![Part {
            bytes: entry.bytes,
            ticked: false,
        }],
    };
    let mut list = TickList::new(entries.iter().map(row).collect());
    let marked = entries
        .iter()
        .position(|entry| Some(entry.path.as_path()) == mark);
    if let Some(marked) = marked {
        list.mark(marked);
    }
    list
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use crate::tui::app::App;
    use crate::tui::jobs::Updates;
    use crate::tui::look::Look;
    use crate::tui::menu;
    use crate::tui::test_home::{Driven, TestHome, screen};

    fn home() -> TestHome {
        let home = TestHome::new();
        home.profile("ai/models/big.bin", 3000);
        home.profile("ai/small/a.txt", 10);
        home.profile("projects/code.rs", 2000);
        home.profile("video.mp4", 1000);
        home
    }

    fn open(home: &TestHome) -> Driven {
        let mut app = Driven::new(Arc::new(home.session()));
        app.open("Explore");
        app
    }

    /// The rows of the list, without the boxes and the sizes.
    fn names(app: &mut Driven) -> Vec<String> {
        let lines = app.lines(80, 24);
        let rows = lines.iter().filter(|line| line.contains("[ ] "));
        rows.map(|line| {
            let row = line.split_once("[ ] ").unwrap().1;
            row.split_whitespace().next().unwrap().to_owned()
        })
        .collect()
    }

    #[test]
    fn the_biggest_comes_first_and_only_keys_that_work_are_named() {
        let home = home();
        let mut app = open(&home);

        assert_eq!(names(&mut app), [r"ai\", r"projects\", "video.mp4"]);
        let lines = app.lines(80, 24);
        assert!(lines[0].starts_with("Explore  "), "{}", lines[0]);
        assert!(lines[0].ends_with(" 5.9 KB"), "{}", lines[0]);
        assert_eq!(
            lines[23],
            "Right open   u folder above   r read again   Esc back"
        );
        app.press(KeyCode::Char(' '));
        assert!(!app.text().contains("[x]"));
        app.press(KeyCode::End);
        app.press(KeyCode::Right);
        assert_eq!(names(&mut app).len(), 3, "a file opens nothing");
        assert_eq!(
            app.lines(80, 24)[23],
            "u folder above   r read again   Esc back"
        );
    }

    #[test]
    fn down_two_folders_and_up_again_keeps_the_cursor() {
        let home = home();
        let mut app = open(&home);

        app.press(KeyCode::Right);
        assert!(!app.text().contains("u folder above"));
        app.press(KeyCode::Down);
        app.press(KeyCode::Right);
        assert_eq!(names(&mut app), ["a.txt"]);

        app.press(KeyCode::Left);
        assert!(app.marked().contains(r"small\"), "{}", app.marked());
        app.press(KeyCode::Esc);
        assert!(app.marked().contains(r"ai\"), "{}", app.marked());
        app.press(KeyCode::Esc);
        assert!(app.marked().starts_with("> Explore"), "{}", app.marked());
    }

    #[test]
    fn u_reads_the_folder_above_the_start() {
        let home = home();
        let mut app = open(&home);

        app.press(KeyCode::Char('u'));

        assert!(app.marked().contains(r"UserProfile\"), "{}", app.marked());
        app.press(KeyCode::Right);
        assert_eq!(names(&mut app), [r"ai\", r"projects\", "video.mp4"]);
        app.press(KeyCode::Esc);
        app.press(KeyCode::Esc);
        assert!(app.marked().starts_with("> Explore"), "{}", app.marked());
    }

    #[test]
    fn a_folder_that_is_gone_is_said_and_r_reads_again() {
        let home = home();
        let mut app = open(&home);
        let profile = home.path().join("UserProfile");
        fs::remove_dir_all(profile.join("ai")).unwrap();

        app.press(KeyCode::Right);

        let text = app.text();
        assert!(text.contains("there is no folder"), "{text}");
        assert!(text.contains(r"ai\"), "stays: {text}");
        app.press(KeyCode::Char('r'));
        assert_eq!(names(&mut app), [r"projects\", "video.mp4"]);
    }

    #[test]
    fn r_returns_to_the_open_folder_when_it_is_still_there() {
        let home = home();
        let mut app = open(&home);
        app.press(KeyCode::Right);
        home.profile("ai/new.bin", 5000);

        app.press(KeyCode::Char('r'));
        assert_eq!(names(&mut app), ["new.bin", r"models\", r"small\"]);
        assert!(app.marked().contains(r"models\"), "{}", app.marked());

        fs::remove_dir_all(home.path().join("UserProfile/ai")).unwrap();
        app.press(KeyCode::Char('r'));
        assert_eq!(names(&mut app), [r"projects\", "video.mp4"]);
    }

    #[test]
    fn going_up_skips_folders_that_are_gone() {
        let home = home();
        let mut app = open(&home);
        app.press(KeyCode::Right);
        app.press(KeyCode::Right);
        fs::remove_dir_all(home.path().join("UserProfile/ai")).unwrap();

        app.press(KeyCode::Esc);

        assert_eq!(names(&mut app), [r"projects\", "video.mp4"]);
    }

    #[test]
    fn an_empty_folder_says_so() {
        let home = TestHome::new();
        fs::create_dir_all(home.path().join("UserProfile/empty")).unwrap();
        let mut app = open(&home);

        app.press(KeyCode::Right);

        let text = app.text();
        assert!(text.contains("This folder is empty."), "{text}");
        assert_eq!(app.lines(80, 24)[23], "r read again   Esc back");
    }

    #[test]
    fn a_name_with_a_control_character_stays_on_its_row() {
        let home = TestHome::new();
        home.profile("one\u{85}two", 1);
        let mut app = open(&home);

        assert!(app.marked().contains("one two"), "{}", app.marked());
    }

    #[test]
    fn it_fits_small_and_large_windows() {
        let home = home();
        home.profile(&format!("{}/a", "long".repeat(20)), 9000);
        let mut app = open(&home);

        for (width, height) in [(60, 15), (120, 40)] {
            let lines = app.lines(width, height);
            assert!(lines[0].starts_with("Explore  "), "{}", lines[0]);
            assert!(lines[0].ends_with(" 14.7 KB"), "{}", lines[0]);
            assert!(lines[2].starts_with("> [ ] long"), "{}", lines[2]);
            assert!(lines[2].ends_with("8.8 KB"), "{}", lines[2]);
            assert!(lines[usize::from(height) - 1].ends_with("Esc back"));
        }
    }

    #[test]
    fn it_says_how_far_it_is_and_a_late_answer_changes_nothing() {
        let home = home();
        let mut app = App::new(menu::ROWS, Look::new(false), Arc::new(home.session()));
        let press = |app: &mut App, code| app.key(KeyEvent::new(code, KeyModifiers::NONE));
        let draw = |app: &mut App| screen(80, 24, |frame| app.draw(frame));
        app.take_work();
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        assert_eq!(draw(&mut app)[2], "Looking...");
        let (updates, sent) = Updates::channel();
        let last: Vec<_> = app
            .take_work()
            .into_iter()
            .map(|work| work(&updates))
            .collect();
        app.receive(sent.try_recv().unwrap().unwrap());
        let line = draw(&mut app)[2].clone();
        assert!(line.starts_with("Looking: 1 folder read, "), "{line}");

        press(&mut app, KeyCode::Esc);
        let menu = draw(&mut app);
        last.into_iter().for_each(|answer| app.receive(answer));

        assert_eq!(draw(&mut app), menu);
    }
}
