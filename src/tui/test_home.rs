//! A temporary home and a screen for the tests of the app. No test touches the real PC.

use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use cclean::{AppRegistry, Place, ProtectedPaths, RecycleBin, Roots, StateFolder};
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Frame, Terminal};
use tempfile::TempDir;

use super::app::App;
use super::jobs::Updates;
use super::look::Look;
use super::menu;
use crate::cli::session::Session;

pub struct TestHome {
    dir: TempDir,
}

impl TestHome {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn local(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.dir.path().join("LocalAppData").join(relative), bytes)
    }

    pub fn profile(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.dir.path().join("UserProfile").join(relative), bytes)
    }

    /// The same, with Windows settings and apps in the test key of this home.
    #[cfg(windows)]
    pub fn session_with_registry(&self) -> Session {
        let mut session = self.session();
        session.roots.apps = AppRegistry::TestKey(self.key());
        session
    }

    #[cfg(windows)]
    fn key(&self) -> String {
        cclean::test_key(&fs::canonicalize(self.path()).unwrap())
    }

    /// What `Session::from_env` gives when the environment names this home.
    pub fn session(&self) -> Session {
        let home = self.dir.path();
        let user_profile = home.join("UserProfile");
        let mut roots = Roots {
            local_appdata: home.join("LocalAppData"),
            roaming_appdata: home.join("AppData"),
            downloads: user_profile.join("Downloads"),
            user_profile,
            recycle_bin: RecycleBin::None,
            windows: None,
            program_data: None,
            state: None,
            processes: || Ok(Vec::new()),
            apps: AppRegistry::None,
        };
        let place = Place::TestHome(home.to_path_buf());
        roots.locate_folders(&place);
        Session {
            protected: ProtectedPaths::from_env(&roots),
            state: StateFolder::new(home),
            place,
            program: PathBuf::from("cclean"),
            roots,
        }
    }
}

/// Removes the test key, also after a failed test.
#[cfg(windows)]
impl Drop for TestHome {
    fn drop(&mut self) {
        // No panic here: a second one would end the test run.
        let _ =
            winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(self.key());
    }
}

/// The app with its real menu, with all work done on this thread.
pub struct Driven(App);

impl Driven {
    pub fn new(session: Arc<Session>) -> Self {
        Self(App::new(menu::ROWS, Look::new(false), session))
    }

    pub fn press(&mut self, code: KeyCode) {
        self.0.key(KeyEvent::new(code, KeyModifiers::NONE));
        self.settle();
    }

    fn settle(&mut self) {
        loop {
            let (updates, sent) = Updates::channel();
            let mut work = self.0.take_work();
            work.extend(self.0.take_change());
            if work.is_empty() {
                return;
            }
            for work in work {
                let last = work(&updates);
                for answer in sent.try_iter() {
                    self.0.receive(answer.unwrap());
                }
                self.0.receive(last);
            }
        }
    }

    /// From the menu to the screen of this row.
    pub fn open(&mut self, title: &str) {
        self.press(KeyCode::Home);
        let marked = format!("> {title}");
        while !self.marked().starts_with(&marked) {
            self.press(KeyCode::Down);
        }
        self.press(KeyCode::Enter);
    }

    pub fn lines(&mut self, width: u16, height: u16) -> Vec<String> {
        screen(width, height, |frame| self.0.draw(frame))
    }

    pub fn text_at(&mut self, width: u16, height: u16) -> String {
        self.lines(width, height).join("\n")
    }

    pub fn text(&mut self) -> String {
        self.text_at(80, 24)
    }

    pub fn marked(&mut self) -> String {
        let lines = self.lines(80, 24);
        lines.into_iter().find(|l| l.starts_with('>')).unwrap()
    }

    /// From a list through the review and its yes to the result.
    pub fn yes(&mut self) {
        self.press(KeyCode::Enter);
        self.agree();
    }

    /// What the loop of the app does after a frame: keys from here on count.
    pub fn listen(&mut self) {
        self.0.starts_to_listen();
    }

    /// From a review through its yes to the result.
    pub fn agree(&mut self) {
        // Drawn once, then the review listens.
        assert!(self.text().contains("Review"));
        self.listen();
        self.press(KeyCode::End);
        let review = self.text();
        assert!(review.contains("y do it"), "{review}");
        self.press(KeyCode::Char('y'));
        let result = self.text();
        assert!(result.starts_with("Result"), "{result}");
    }
}

fn write_file(path: &Path, bytes: usize) -> PathBuf {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![b'x'; bytes]).unwrap();
    path.to_path_buf()
}

pub fn set_age(path: &Path, days: u64) {
    let age = Duration::from_secs(days * 24 * 60 * 60);
    let modified = FileTimes::new().set_modified(SystemTime::now() - age);
    let file = File::options().write(true).open(path).unwrap();
    file.set_times(modified).unwrap();
}

/// The lines of a drawn frame, without their trailing blanks.
pub fn screen(width: u16, height: u16, draw: impl FnOnce(&mut Frame)) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(draw).unwrap();
    lines_of(&terminal)
}

/// A screen as one line of words. The paths of a test home are as long as the temp folder of the
/// PC, so where a sentence wraps differs from one PC to the next.
pub fn flowed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What is on the screen now, in the same form.
pub fn lines_of(terminal: &Terminal<TestBackend>) -> Vec<String> {
    let buffer = terminal.backend().buffer();
    buffer
        .content()
        .chunks(usize::from(buffer.area.width))
        .map(|line| {
            let text: String = line.iter().map(|cell| cell.symbol()).collect();
            text.trim_end().to_owned()
        })
        .collect()
}
