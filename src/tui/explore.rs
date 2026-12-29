//! The Explore screen: what fills a folder, to walk through. One reading gives the sizes of all
//! folders below the start; the files of a folder are listed when it is opened. What is ticked on
//! the way goes to the review in one go.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use cclean::{
    EntryKind, FolderEntry, FolderSizes, FoundFiles, find_files, list_folder, start_folder,
};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::text::Text;

use super::clean::draw_below;
use super::explore_ticks::Ticks;
use super::jobs::{Answer, Updates};
use super::look::{self, Look};
use super::tick_list::{Part, Row, TickList, cut_middle};
use crate::cli::explore::{
    DEFAULT_MIN_BYTES, HOW_TO_FREE, entry_name, refusals, refused, unread, unreadable,
};
use crate::cli::output::human_bytes;
use crate::cli::session::Session;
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

/// Looks for the biggest files below `folder`, at any depth.
pub fn find(folder: PathBuf, reading: u64) -> Answer {
    let found = find_files(&folder, DEFAULT_MIN_BYTES);
    Answer::BigFiles {
        reading,
        folder,
        found,
    }
}

/// Looks up which of these paths cannot go to the Recycle Bin. In a thread, because the installed
/// apps are read for it and a folder can have thousands of files.
pub fn check(session: &Session, reading: u64, paths: Vec<PathBuf>) -> Answer {
    let refusals = refusals(session);
    let reasons = paths
        .into_iter()
        .filter_map(|path| refusals.why_not(&path).map(|why| (path, why)))
        .collect();
    Answer::Refused { reading, reasons }
}

/// What a key on this screen leads to.
pub enum Reply {
    Stay,
    Back,
    /// All below this folder is to be read.
    Read(PathBuf),
    /// The biggest files below this folder are wanted.
    Find(PathBuf),
    /// These are to go to the review.
    Make(Vec<PathBuf>),
}

pub struct Explore {
    /// The folder that was read with all below it.
    start: PathBuf,
    ticks: Ticks,
    /// Why a path cannot go, for each one that was shown since the last reading. `None` where no
    /// reason is known, also while it is looked up.
    reasons: HashMap<PathBuf, Option<String>>,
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
    entries: Entries,
    /// Set while the biggest files take the place of the entries.
    files: Option<Files>,
    /// What the last key could not do, until the next one.
    said: Option<String>,
    /// Whether the answer to `?` is shown, until a key closes it.
    asked: bool,
}

/// The biggest files below the open folder.
enum Files {
    Looking,
    Found { files: Entries, skipped_dirs: u64 },
}

/// Files and folders with their rows.
struct Entries {
    entries: Vec<FolderEntry>,
    list: TickList,
}

impl Explore {
    pub fn new(start: PathBuf) -> Self {
        let state = reading(start.clone(), None);
        Self {
            start,
            ticks: Ticks::default(),
            reasons: HashMap::new(),
            state,
        }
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
                self.ticks.read_again(&sizes);
                State::Read(Box::new(Open {
                    sizes,
                    entries: Entries::of_folder(entries, mark.as_deref()),
                    folder,
                    files: None,
                    said: None,
                    asked: false,
                }))
            }
            Err(why) => State::Failed(why),
        };
        self.show_ticks();
    }

    pub fn found_files(&mut self, folder: &Path, found: FoundFiles) {
        if let State::Read(open) = &mut self.state
            && open.folder == folder
            && let Some(files @ Files::Looking) = &mut open.files
        {
            *files = Files::Found {
                skipped_dirs: found.skipped_dirs,
                files: Entries::of_files(found, folder),
            };
        }
        self.show_ticks();
    }

    /// The shown paths that nobody looked up yet. Each is handed out once.
    pub fn unchecked(&mut self) -> Vec<PathBuf> {
        let State::Read(open) = &mut self.state else {
            return Vec::new();
        };
        let Some(shown) = open.shown() else {
            return Vec::new();
        };
        let paths = shown.entries.iter().map(|entry| &entry.path);
        let new: Vec<PathBuf> = paths
            .filter(|path| !self.reasons.contains_key(*path))
            .cloned()
            .collect();
        self.reasons
            .extend(new.iter().map(|path| (path.clone(), None)));
        new
    }

    /// Takes over the reasons. A tick that was faster than its reason goes again.
    pub fn checked(&mut self, reasons: HashMap<PathBuf, String>) {
        for (path, why) in reasons {
            self.ticks.untick(&path);
            self.reasons.insert(path, Some(why));
        }
        self.show_ticks();
    }

    /// Says why the ticks did not become items. They stay.
    pub fn refused(&mut self, why: String) {
        if let State::Read(open) = &mut self.state {
            open.said = Some(format!("This cannot be done: {why} Nothing was changed."));
        }
    }

    /// After a change nothing is ticked, and the sizes are no longer so.
    pub fn changed(&mut self) -> Reply {
        self.ticks.clear();
        self.read_again()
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
        if std::mem::take(&mut open.asked) {
            return Reply::Stay;
        }
        match code {
            KeyCode::Char('?') => open.asked = true,
            KeyCode::Char(' ') => {
                if let Some(shown) = open.shown() {
                    shown.toggle(&mut self.ticks);
                }
            }
            KeyCode::Enter => {
                let paths = self.ticks.paths();
                if !paths.is_empty() {
                    return Reply::Make(paths);
                }
                open.said = Some("Nothing is selected.".to_owned());
            }
            KeyCode::Char('r') if open.files.is_none() => return self.read_again(),
            KeyCode::Char('r') => return open.find_files(),
            KeyCode::Char('f') if open.files.is_none() => return open.find_files(),
            KeyCode::Char('f') | KeyCode::Esc | KeyCode::Left if open.files.is_some() => {
                open.files = None;
            }
            KeyCode::Esc | KeyCode::Left => {
                if let Reply::Back = self.up() {
                    return Reply::Back;
                }
            }
            KeyCode::Right => open.open_marked(),
            KeyCode::Char('u') if open.is_at(&self.start) => return self.above(),
            _ => {
                if let Some(shown) = open.shown() {
                    shown.list.key(code);
                }
                return Reply::Stay;
            }
        }
        self.show_ticks();
        Reply::Stay
    }

    /// Brings the boxes and the reasons of the rows up to date.
    fn show_ticks(&mut self) {
        if let State::Read(open) = &mut self.state
            && let Some(shown) = open.shown()
        {
            shown.show_ticks(&self.ticks, &self.reasons);
        }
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

    /// Reads all again and returns to the open folder and the marked entry.
    fn read_again(&mut self) -> Reply {
        let State::Read(open) = &self.state else {
            return Reply::Stay;
        };
        let folder = open.folder.clone();
        let mark = open.entries.marked().map(|entry| entry.path.clone());
        self.read_from(self.start.clone(), folder, mark)
    }

    fn read_from(&mut self, start: PathBuf, open: PathBuf, mark: Option<PathBuf>) -> Reply {
        self.start = start.clone();
        self.reasons.clear();
        self.state = reading(open, mark);
        Reply::Read(start)
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        let (folder, text, keys) = match &mut self.state {
            State::Reading { line, .. } => (&self.start, line.as_str(), "Esc back"),
            State::Failed(why) => (&self.start, why.as_str(), "r read again   Esc back"),
            State::Read(open) => return open.draw(frame, look, &self.start, &self.ticks),
        };
        let title = title("Explore", folder, "", frame.area().width);
        let body = look::frame(frame, look, &title, "", keys);
        let text = wrapped_to(text, usize::from(body.width));
        frame.render_widget(Text::raw(text), body);
    }
}

impl Open {
    /// The rows on the screen, or `None` while the biggest files are looked for.
    fn shown(&mut self) -> Option<&mut Entries> {
        match &mut self.files {
            None => Some(&mut self.entries),
            Some(Files::Looking) => None,
            Some(Files::Found { files, .. }) => Some(files),
        }
    }

    /// Whether the entries of the start folder are shown.
    fn is_at(&self, start: &Path) -> bool {
        self.files.is_none() && self.folder == start
    }

    fn marked_folder(&self) -> Option<&Path> {
        self.entries
            .marked()
            .filter(|entry| self.files.is_none() && entry.kind == EntryKind::Folder)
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
        self.entries = Entries::of_folder(entries(&folder, &self.sizes)?, mark);
        self.folder = folder;
        Ok(())
    }

    fn find_files(&mut self) -> Reply {
        self.files = Some(Files::Looking);
        Reply::Find(self.folder.clone())
    }

    fn draw(&mut self, frame: &mut Frame, look: Look, start: &Path, ticks: &Ticks) {
        let width = frame.area().width;
        let keys = if self.asked {
            "Any key closes this".to_owned()
        } else {
            self.keys(start, ticks, usize::from(width))
        };
        let (name, bytes, skipped_dirs) = match &self.files {
            None => (
                "Explore",
                Some(self.entries.bytes()),
                self.sizes.skipped_dirs(),
            ),
            Some(Files::Looking) => ("Biggest files", None, 0),
            Some(Files::Found {
                files,
                skipped_dirs,
            }) => ("Biggest files", Some(files.bytes()), *skipped_dirs),
        };
        let right = ticks
            .selected()
            .or(bytes.map(human_bytes))
            .unwrap_or_default();
        let title = title(name, &self.folder, &right, width);
        let body = look::frame(frame, look, &title, &right, &keys);
        let columns = usize::from(body.width);
        if self.asked {
            let text = wrapped_to(&self.answer(), columns);
            frame.render_widget(Text::raw(text), body);
            return;
        }

        let below = [
            self.said.clone().unwrap_or_default(),
            unread(skipped_dirs).trim().to_owned(),
        ]
        .join("\n");
        let below = below.trim();
        let below = (!below.is_empty()).then(|| wrapped_to(below, columns));
        let area = draw_below(frame, body, &below);
        let is_files = self.files.is_some();
        let least = human_bytes(DEFAULT_MIN_BYTES);
        let text = match self.shown() {
            None => format!("Looking for files of {least} and more..."),
            Some(shown) if !shown.entries.is_empty() => return shown.list.draw(frame, area, look),
            Some(_) if is_files => {
                format!("There are no files of {least} and more in this folder.")
            }
            Some(_) => "This folder is empty.".to_owned(),
        };
        frame.render_widget(Text::raw(text), area);
    }

    /// The keys that do something now. In a narrow window those that `?` explains are left out.
    fn keys(&mut self, start: &Path, ticks: &Ticks, width: usize) -> String {
        const GAP: &str = "   ";
        let is_files = self.files.is_some();
        let can_tick = self.shown().is_some_and(|shown| shown.can_toggle(ticks));
        let can_open = self.marked_folder().is_some();
        let can_go_above = self.is_at(start) && start.parent().is_some();
        let mut keys = vec![
            ("Space select", can_tick),
            ("Right open", can_open),
            ("f big files", !is_files),
            ("u folder above", can_go_above),
            ("r read again", true),
            ("? help", true),
            ("Enter review", true),
            ("f folders", is_files),
            ("Esc back", true),
        ];
        keys.retain(|(_, works)| *works);
        let mut keys: Vec<&str> = keys.into_iter().map(|(key, _)| key).collect();
        for spare in ["r read again", "u folder above", "f folders", "f big files"] {
            if keys.join(GAP).len() > width {
                keys.retain(|key| *key != spare);
            }
        }
        keys.join(GAP)
    }

    /// The answer to `?`: what a tick on the marked row does, and the keys.
    fn answer(&mut self) -> String {
        let mut text = String::new();
        if let Some(shown) = self.shown()
            && let Some(entry) = shown.marked()
        {
            text.push_str(&one_line(&entry.path.to_string_lossy()));
            text.push('\n');
            match shown.list.refusal() {
                Some(why) => text.push_str(&one_line(why)),
                None => text.push_str(&format!(
                    "It can go to the Recycle Bin. You can restore it there. {HOW_TO_FREE}"
                )),
            }
            text.push_str("\n\n");
        }
        let least = human_bytes(DEFAULT_MIN_BYTES);
        text.push_str(&format!(
            "Space selects, also in more than one folder. A folder goes with all that is in it.\n\
             f     files of {least} and more below this folder, and back\n\
             u     the folder above the first one\n\
             r     read again\n"
        ));
        text
    }
}

impl Entries {
    fn new(entries: Vec<FolderEntry>, title: impl Fn(&FolderEntry) -> String) -> Self {
        let row = |entry: &FolderEntry| Row {
            heading: None,
            title: title(entry),
            right: human_bytes(entry.bytes),
            tag: "",
            details: Vec::new(),
            refusal: None,
            parts: vec![Part {
                bytes: entry.bytes,
                ticked: false,
            }],
        };
        let list = TickList::new(entries.iter().map(row).collect());
        Self { entries, list }
    }

    /// What is in a folder, with the cursor on `mark` when that is in it.
    fn of_folder(entries: Vec<FolderEntry>, mark: Option<&Path>) -> Self {
        let marked = entries
            .iter()
            .position(|entry| Some(entry.path.as_path()) == mark);
        let mut shown = Self::new(entries, |entry| entry_name(entry, false));
        if let Some(marked) = marked {
            shown.list.mark(marked);
        }
        shown
    }

    /// Files at any depth below `folder`, each with its path from there.
    fn of_files(found: FoundFiles, folder: &Path) -> Self {
        let entry = |file: cclean::FoundFile| FolderEntry {
            path: file.path,
            kind: EntryKind::File,
            bytes: file.bytes,
        };
        Self::new(found.files.into_iter().map(entry).collect(), |entry| {
            let path = entry.path.strip_prefix(folder).unwrap_or(&entry.path);
            path.to_string_lossy().into_owned()
        })
    }

    fn marked(&self) -> Option<&FolderEntry> {
        self.entries.get(self.list.marked())
    }

    fn bytes(&self) -> u64 {
        self.entries.iter().map(|entry| entry.bytes).sum()
    }

    /// Whether Space does something on the marked row. A tick can always be taken back.
    fn can_toggle(&self, ticks: &Ticks) -> bool {
        self.marked()
            .is_some_and(|entry| self.list.can_tick() || ticks.holds(&entry.path))
    }

    fn toggle(&self, ticks: &mut Ticks) {
        let Some(entry) = self.marked().filter(|_| self.can_toggle(ticks)) else {
            return;
        };
        if ticks.holds(&entry.path) {
            ticks.untick(&entry.path);
        } else {
            ticks.tick(&entry.path, entry.bytes);
        }
    }

    fn show_ticks(&mut self, ticks: &Ticks, reasons: &HashMap<PathBuf, Option<String>>) {
        for (row, entry) in self.entries.iter().enumerate() {
            let refusal = match ticks.around(&entry.path) {
                Some(folder) => Some(goes_with(folder)),
                None => reasons.get(&entry.path).cloned().flatten(),
            };
            self.list.set_refusal(row, refusal);
            self.list
                .set_parts(row, ticks.parts(&entry.path, entry.bytes));
        }
    }
}

fn goes_with(folder: &Path) -> String {
    let name = folder.file_name().unwrap_or(folder.as_os_str());
    format!(
        "It goes with the selected folder {}.",
        name.to_string_lossy()
    )
}

fn reading(open: PathBuf, mark: Option<PathBuf>) -> State {
    State::Reading {
        line: "Looking...".to_owned(),
        open,
        mark,
    }
}

/// The name of the screen and the folder, with room left for `right` at the end of the line.
fn title(name: &str, folder: &Path, right: &str, width: u16) -> String {
    let room = usize::from(width).saturating_sub(name.len() + 2 + right.len() + 2);
    let folder = one_line(&folder.to_string_lossy());
    format!("{name}  {}", cut_middle(&folder, room))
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

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use cclean::read_plan;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use crate::cli::explore::{DeleteArgs, ExploreAction, selection};
    use crate::tui::app::App;
    use crate::tui::jobs::Updates;
    use crate::tui::look::Look;
    use crate::tui::menu;
    use crate::tui::test_home::{Driven, TestHome, flowed, screen};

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
            "Space select   Right open   f big files   ? help   Enter review   Esc back"
        );
        assert!(app.lines(120, 24)[23].contains("   u folder above   r read again   "));
        app.press(KeyCode::End);
        app.press(KeyCode::Right);
        assert_eq!(names(&mut app).len(), 3, "a file opens nothing");
        assert_eq!(
            app.lines(80, 24)[23],
            "Space select   f big files   u folder above   ? help   Enter review   Esc back"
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
        assert_eq!(
            app.lines(80, 24)[23],
            "f big files   r read again   ? help   Enter review   Esc back"
        );
    }

    #[test]
    fn a_name_with_a_control_character_stays_on_its_row() {
        let home = TestHome::new();
        home.profile("one\u{85}two", 1);
        let mut app = open(&home);

        assert!(app.marked().contains("one two"), "{}", app.marked());
    }

    /// Puts the cursor on the row with this name.
    fn go_to(app: &mut Driven, name: &str) {
        app.press(KeyCode::Home);
        for _ in 0..20 {
            if app.marked().contains(name) {
                return;
            }
            app.press(KeyCode::Down);
        }
        panic!("no row {name}: {}", app.text());
    }

    fn tick(app: &mut Driven, name: &str) {
        go_to(app, name);
        app.press(KeyCode::Char(' '));
    }

    fn header(app: &mut Driven) -> String {
        app.lines(80, 24)[0].clone()
    }

    fn row(app: &mut Driven, name: &str) -> String {
        go_to(app, name);
        app.marked()
    }

    /// A file that the list of the biggest files shows.
    fn big_file(home: &TestHome, relative: &str) -> PathBuf {
        let path = home.profile(relative, 0);
        let file = File::options().write(true).open(&path).unwrap();
        file.set_len(100 * 1024 * 1024).unwrap();
        path
    }

    fn in_bin(home: &TestHome) -> usize {
        fs::read_dir(home.path().join("RecycleBin")).map_or(0, Iterator::count)
    }

    #[test]
    fn ticks_of_two_folders_go_to_the_bin_after_one_yes() {
        let home = home();
        let profile = home.path().join("UserProfile");
        let mut app = open(&home);
        tick(&mut app, "video.mp4");
        go_to(&mut app, r"ai\");
        app.press(KeyCode::Right);
        tick(&mut app, r"small\");
        assert!(header(&mut app).ends_with(" 2 selected, 1010 B"));

        app.press(KeyCode::Enter);

        let review = flowed(&app.text());
        assert!(review.contains("video.mp4"), "{review}");
        assert!(review.contains(r"ai\small"), "{review}");
        assert!(review.contains("Recycle Bin"), "{review}");
        assert!(!review.to_lowercase().contains("freed"), "{review}");
        app.agree();
        let result = flowed(&app.text());
        assert!(result.contains("In the Recycle Bin: "), "{result}");
        assert!(!result.to_lowercase().contains("freed"), "{result}");
        assert!(result.contains("Esc back to the folders"), "{result}");
        assert!(!profile.join("video.mp4").exists());
        assert!(!profile.join("ai/small").exists());
        assert!(profile.join("ai/models/big.bin").exists());
        assert!(in_bin(&home) > 0);

        app.press(KeyCode::Esc);
        assert_eq!(names(&mut app), [r"models\"], "the open folder, read again");
        assert!(header(&mut app).ends_with(" 2.9 KB"));
        app.press(KeyCode::Esc);
        assert_eq!(names(&mut app), [r"ai\", r"projects\"]);
        assert!(header(&mut app).ends_with(" 4.9 KB"));
        assert!(row(&mut app, r"ai\").ends_with(" 2.9 KB"));
        app.press(KeyCode::Esc);
        assert!(app.marked().starts_with("> Explore"), "{}", app.marked());
    }

    #[test]
    fn a_folder_takes_over_the_ticks_in_it() {
        let home = TestHome::new();
        home.profile("old/big.bin", 3000);
        home.profile("old/small/a.txt", 10);
        let mut app = open(&home);
        app.press(KeyCode::Right);
        tick(&mut app, r"small\");
        app.press(KeyCode::Esc);
        assert!(row(&mut app, r"old\").contains("[-]"));

        tick(&mut app, r"old\");

        assert!(app.marked().contains("[x]"), "{}", app.marked());
        assert!(header(&mut app).ends_with(" 1 selected, 2.9 KB"));
        app.press(KeyCode::Right);
        let text = app.text();
        let why = "It goes with the selected folder old.";
        assert_eq!(text.matches(why).count(), 2, "{text}");
        tick(&mut app, r"small\");
        assert!(header(&mut app).ends_with(" 1 selected, 2.9 KB"));

        app.press(KeyCode::Enter);
        let review = flowed(&app.text());
        let count = review.matches("Move to the Recycle Bin: ").count();
        assert_eq!(count, 1, "{review}");
        assert!(!review.contains("small"), "{review}");

        app.listen();
        app.press(KeyCode::Esc);
        app.press(KeyCode::Esc);
        tick(&mut app, r"old\");
        assert!(app.marked().contains("[ ]"), "{}", app.marked());
        app.press(KeyCode::Enter);
        assert!(app.text().contains("Nothing is selected."));
    }

    #[test]
    fn any_other_key_in_the_review_moves_nothing() {
        let home = home();
        let mut app = open(&home);
        tick(&mut app, "video.mp4");

        for key in [KeyCode::Enter, KeyCode::Char('n'), KeyCode::Char(' ')] {
            app.press(KeyCode::Enter);
            assert!(app.text().contains("y do it"), "{}", app.text());
            app.listen();
            app.press(key);
            assert!(header(&mut app).ends_with(" 1 selected, 1000 B"));
        }

        assert!(home.path().join("UserProfile/video.mp4").exists());
        assert_eq!(in_bin(&home), 0);
    }

    #[test]
    fn a_protected_folder_cannot_be_ticked_and_says_why() {
        let home = home();
        let mut app = open(&home);

        tick(&mut app, r"projects\");

        assert!(app.marked().contains("[ ]"), "{}", app.marked());
        assert!(!app.lines(80, 24)[23].contains("Space"));
        let text = flowed(&app.text());
        assert!(text.contains("where your code is"), "{text}");
        app.press(KeyCode::Char('?'));
        let text = flowed(&app.text());
        assert!(text.contains("where your code is"), "{text}");
        app.press(KeyCode::Esc);
        app.press(KeyCode::Enter);
        assert!(app.text().contains("Nothing is selected."));
    }

    #[test]
    fn what_is_in_a_git_work_tree_cannot_be_ticked_and_says_why() {
        let home = home();
        home.profile("site/.git/HEAD", 1);
        home.profile("site/notes.txt", 5000);
        let mut app = open(&home);
        app.press(KeyCode::Home);
        app.press(KeyCode::Right);

        tick(&mut app, "notes.txt");

        assert!(app.marked().contains("[ ]"), "{}", app.marked());
        let text = flowed(&app.text());
        assert!(text.contains("It lies in a git repository"), "{text}");
        app.press(KeyCode::Enter);
        assert!(app.text().contains("Nothing is selected."));
    }

    #[test]
    fn a_git_repository_deep_inside_is_refused_at_enter_and_the_ticks_stay() {
        let home = home();
        home.profile("old/work/site/.git/HEAD", 10);
        let mut app = open(&home);
        tick(&mut app, r"old\");
        tick(&mut app, "video.mp4");

        app.press(KeyCode::Enter);

        let text = flowed(&app.text());
        assert!(text.starts_with("Explore"), "{text}");
        assert!(text.contains("It holds a git repository"), "{text}");
        assert!(text.contains(r"UserProfile\old"), "{text}");
        assert!(text.contains("Nothing was changed."), "{text}");
        assert!(header(&mut app).ends_with(" 2 selected, 1010 B"));
        assert_eq!(app.text().matches("[x]").count(), 2);
        assert_eq!(in_bin(&home), 0);
    }

    #[test]
    fn a_tick_in_the_file_list_is_the_tick_of_the_folder_list() {
        let home = home();
        big_file(&home, "ai/models/huge.gguf");
        big_file(&home, "disk.img");
        let mut app = open(&home);

        app.press(KeyCode::Char('f'));

        assert_eq!(names(&mut app), [r"ai\models\huge.gguf", "disk.img"]);
        tick(&mut app, "huge.gguf");
        tick(&mut app, "disk.img");
        assert!(header(&mut app).ends_with(" 2 selected, 200.0 MB"));
        app.press(KeyCode::Char('f'));
        assert!(row(&mut app, "disk.img").contains("[x]"));
        assert!(row(&mut app, r"ai\").contains("[-]"));
        app.press(KeyCode::Right);
        app.press(KeyCode::Right);
        assert!(row(&mut app, "huge.gguf").contains("[x]"));
        app.press(KeyCode::Char(' '));

        app.press(KeyCode::Char('f'));
        assert!(app.marked().contains("[ ] huge.gguf"), "{}", app.marked());
        app.press(KeyCode::Esc);
        assert_eq!(names(&mut app), ["huge.gguf", "big.bin"]);
        assert!(header(&mut app).ends_with(" 1 selected, 100.0 MB"));
    }

    #[test]
    fn without_big_files_the_list_says_so() {
        let mut app = open(&home());
        app.press(KeyCode::Char('f'));
        let text = app.text();
        assert!(text.contains("no files of 100.0 MB and more"), "{text}");
        app.press(KeyCode::Esc);
        assert_eq!(names(&mut app).len(), 3);
    }

    #[test]
    fn a_tick_on_what_is_gone_goes_with_the_next_reading() {
        let home = home();
        let mut app = open(&home);
        tick(&mut app, "video.mp4");
        fs::remove_file(home.path().join("UserProfile/video.mp4")).unwrap();

        app.press(KeyCode::Enter);
        let text = flowed(&app.text());
        assert!(text.contains("It does not exist."), "{text}");

        app.press(KeyCode::Char('r'));
        assert!(!header(&mut app).contains("selected"));
    }

    #[test]
    fn the_items_are_those_of_the_command() {
        let home = home();
        let session = home.session();
        let profile = home.path().join("UserProfile");
        let paths = ["ai/small", "video.mp4"].map(|name| profile.join(name));
        let action = ExploreAction::Delete(DeleteArgs {
            paths: paths.to_vec(),
        });
        let named = selection(&action, &session).unwrap().items;

        let mut app = open(&home);
        tick(&mut app, "video.mp4");
        go_to(&mut app, r"ai\");
        app.press(KeyCode::Right);
        tick(&mut app, r"small\");
        app.yes();

        let plans = fs::read_dir(session.state.path().join("plans")).unwrap();
        let files: Vec<PathBuf> = plans.map(|plan| plan.unwrap().path()).collect();
        let [plan] = files.as_slice() else {
            panic!("one plan: {files:?}");
        };
        let id = Path::new(plan).file_stem().unwrap().to_string_lossy();
        assert_eq!(read_plan(&session.state, &id).unwrap().items, named);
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
            app.press(KeyCode::Char('?'));
            let help = app.text_at(width, height);
            assert!(help.contains("r     read again"), "{help}");
            assert!(help.contains("Any key closes this"), "{help}");
            app.press(KeyCode::Esc);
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
