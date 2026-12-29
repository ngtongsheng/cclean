//! A temporary home for the command tests. No test touches the real PC.

use std::fs::{self, File, FileTimes};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use tempfile::TempDir;

const BIN: &str = env!("CARGO_BIN_EXE_cclean");

pub struct Home {
    pub dir: TempDir,
    pub local_appdata: PathBuf,
    pub user_profile: PathBuf,
}

impl Home {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let local_appdata = dir.path().join("LocalAppData");
        let user_profile = dir.path().join("UserProfile");
        fs::create_dir_all(&local_appdata).unwrap();
        fs::create_dir_all(&user_profile).unwrap();
        fs::create_dir_all(dir.path().join("AppData")).unwrap();
        Self {
            dir,
            local_appdata,
            user_profile,
        }
    }

    /// A home whose Temp folder lies in a protected one, so cleaning it fails.
    pub fn protected_temp() -> Self {
        let mut home = Self::new();
        home.local_appdata = home.user_profile.join("vault").join("LocalAppData");
        home
    }

    /// 100 bytes of free Temp files and 600 bytes of a model cache that needs a yes.
    pub fn filled() -> Self {
        let home = Self::new();
        home.local("Temp/a.tmp", 100);
        home.profile(".cache/torch/model.pt", 600);
        home
    }

    pub fn local(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.local_appdata.join(relative), bytes)
    }

    pub fn profile(&self, relative: &str, bytes: usize) -> PathBuf {
        write_file(&self.user_profile.join(relative), bytes)
    }

    pub fn state(&self) -> PathBuf {
        self.dir.path().join("state")
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(BIN);
        command
            .args(args)
            .env("LOCALAPPDATA", &self.local_appdata)
            .env("USERPROFILE", &self.user_profile)
            .env("APPDATA", self.dir.path().join("AppData"))
            // Around the fake profile, or cclean does not take it for a test home.
            .env("CCLEAN_HOME", self.dir.path());
        command
    }

    /// Without a terminal: stdin is empty.
    pub fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    pub fn run_with_input(&self, args: &[&str], input: &str) -> Output {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // It may end without reading.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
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

pub fn text(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

/// Checks the exit code and that stderr is empty.
pub fn expect(output: &Output, code: i32) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "stderr: {stderr}");
    assert!(stderr.is_empty(), "stderr: {stderr}");
}

/// Checks the exit code and that stderr is one line, the one that says why, and returns it.
pub fn why(output: &Output, code: i32) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "stderr: {stderr}");
    assert_eq!(stderr.lines().count(), 1, "stderr: {stderr}");
    assert_why(&stderr, code);
    stderr.trim_end().to_owned()
}

/// As `json`, for a call whose report on stdout ends with exit 1 or 3: stderr says why.
pub fn reported(output: &Output, code: i32) -> Value {
    why(output, code);
    serde_json::from_slice(&output.stdout).unwrap()
}

fn assert_why(stderr: &str, code: i32) {
    let last = stderr.lines().last().unwrap_or_default();
    let start = if code == 3 { "plan " } else { "error: " };
    assert!(last.starts_with(start), "stderr: {stderr}");
}

/// As `reported`, for a call that asks: stderr first says why no window opened.
pub fn asked(output: &Output, code: i32) -> Value {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(code), "stderr: {stderr}");
    assert!(stderr.starts_with("no window: "), "stderr: {stderr}");
    assert_why(&stderr, code);
    serde_json::from_slice(&output.stdout).unwrap()
}

/// The one JSON document of a call that ended with this code.
pub fn json(output: &Output, code: i32) -> Value {
    expect(output, code);
    serde_json::from_slice(&output.stdout).unwrap()
}
