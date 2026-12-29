//! A temporary home and a screen for the tests of the app. No test touches the real PC.

use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use cclean::{AppRegistry, Place, ProtectedPaths, RecycleBin, Roots, StateFolder};
use ratatui::backend::TestBackend;
use ratatui::{Frame, Terminal};
use tempfile::TempDir;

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
