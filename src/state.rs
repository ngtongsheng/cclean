use std::env;
use std::fmt;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::roots::Roots;

const FORMAT_VERSION: u64 = 1;
const LOCK_FILE: &str = "change.lock";
const TICKET_LOCK_FILE: &str = "tickets.lock";
const WINDOW_LOCK_FILE: &str = "window.lock";
const OPENING_LOCK_FILE: &str = "opening.lock";

/// Another program, such as a virus scanner or a second cclean, can hold a file for a moment.
const ATTEMPTS: u32 = 10;
const ATTEMPT_PAUSE: Duration = Duration::from_millis(20);

/// Where cclean keeps its plans and runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateFolder {
    path: PathBuf,
}

/// One kind of numbered file in the state folder.
pub(crate) struct RecordKind {
    word: &'static str,
    folder: &'static str,
    letter: char,
    /// How many of the newest are kept.
    keep: usize,
    /// Records with the same numbers that go when one of these goes.
    attached: Option<&'static RecordKind>,
}

pub(crate) const PLANS: RecordKind = RecordKind {
    word: "plan",
    folder: "plans",
    letter: 'p',
    keep: 50,
    attached: Some(&TICKETS),
};

/// One for each plan that a person was asked about, with the number of the plan.
pub(crate) const TICKETS: RecordKind = RecordKind {
    word: "ticket",
    folder: "tickets",
    letter: 'p',
    keep: 50,
    attached: None,
};

pub(crate) const RUNS: RecordKind = RecordKind {
    word: "run",
    folder: "runs",
    letter: 'r',
    keep: 200,
    attached: None,
};

/// Held while cclean changes something. Windows lets go of it when the process ends, however
/// it ends.
pub(crate) struct Lock {
    _file: File,
}

#[derive(Debug)]
pub enum StateError {
    NotFound { word: &'static str, id: String },
    Io { path: PathBuf, error: io::Error },
    Broken { path: PathBuf, detail: String },
    UnknownVersion { path: PathBuf, version: u64 },
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound { word, id } => write!(f, "there is no {word} \"{id}\""),
            Self::Io { path, error } => write!(f, "could not use {}: {error}", path.display()),
            Self::Broken { path, detail } => {
                write!(f, "{} is damaged: {detail}", path.display())
            }
            Self::UnknownVersion { path, version } => write!(
                f,
                "{} has format version {version}, but this cclean only knows version {FORMAT_VERSION}",
                path.display()
            ),
        }
    }
}

impl std::error::Error for StateError {}

pub(crate) fn io_error(path: &Path) -> impl FnOnce(io::Error) -> StateError {
    let path = path.to_path_buf();
    move |error| StateError::Io { path, error }
}

#[derive(Serialize)]
struct Versioned<'a, T> {
    version: u64,
    #[serde(flatten)]
    record: &'a T,
}

#[derive(Deserialize)]
struct VersionOnly {
    version: u64,
}

impl RecordKind {
    fn id(&self, number: u64) -> String {
        format!("{}{number}", self.letter)
    }

    /// Only an id that cclean itself would write has a number, so an id is never a path.
    fn number(&self, id: &str) -> Option<u64> {
        let number = id.strip_prefix(self.letter)?.parse().ok()?;
        (self.id(number) == id).then_some(number)
    }

    fn not_found(&self, id: &str) -> StateError {
        StateError::NotFound {
            word: self.word,
            id: id.to_owned(),
        }
    }
}

impl StateFolder {
    /// The state folder in `home`, the folder that `CCLEAN_HOME` names.
    pub fn new(home: &Path) -> Self {
        Self {
            path: home.join("state"),
        }
    }

    /// In `CCLEAN_HOME`, else in `%LOCALAPPDATA%\cclean`.
    pub fn from_env(roots: &Roots) -> Self {
        match cclean_home() {
            Some(home) => Self::new(&home),
            None => Self::new(&roots.local_appdata.join("cclean")),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn file(&self, kind: &RecordKind, id: &str) -> PathBuf {
        self.path.join(kind.folder).join(format!("{id}.json"))
    }

    /// Saves a new record under the next free number and removes the oldest ones.
    pub(crate) fn create<T: Serialize>(
        &self,
        kind: &RecordKind,
        make: impl FnOnce(String) -> T,
    ) -> Result<T, StateError> {
        let folder = self.path.join(kind.folder);
        fs::create_dir_all(&folder).map_err(io_error(&folder))?;
        let numbers = self.numbers(kind)?;
        let mut number = numbers.last().map_or(1, |last| last + 1);
        let id = loop {
            let id = kind.id(number);
            let path = self.file(kind, &id);
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => break id,
                Err(err) if err.kind() == ErrorKind::AlreadyExists => number += 1,
                Err(err) => return Err(io_error(&path)(err)),
            }
        };
        let record = make(id.clone());
        self.write(kind, &id, &record)?;

        let surplus = (numbers.len() + 1).saturating_sub(kind.keep);
        for old in &numbers[..surplus] {
            let id = kind.id(*old);
            // An old record that cannot be removed now is tried again with the next new one.
            if kind.attached.is_none_or(|kind| self.remove(kind, &id)) {
                self.remove(kind, &id);
            }
        }
        Ok(record)
    }

    /// Whether the record is gone afterwards.
    fn remove(&self, kind: &RecordKind, id: &str) -> bool {
        match fs::remove_file(self.file(kind, id)) {
            Ok(()) => true,
            Err(err) => err.kind() == ErrorKind::NotFound,
        }
    }

    /// Replaces a record in one step, so that a reader or a crash never meets half of it.
    pub(crate) fn write<T: Serialize>(
        &self,
        kind: &RecordKind,
        id: &str,
        record: &T,
    ) -> Result<(), StateError> {
        let folder = self.path.join(kind.folder);
        fs::create_dir_all(&folder).map_err(io_error(&folder))?;
        let path = self.file(kind, id);
        let unfinished = path.with_extension("json.tmp");
        let text = serde_json::to_vec_pretty(&Versioned {
            version: FORMAT_VERSION,
            record,
        })
        .map_err(|err| io_error(&path)(err.into()))?;
        File::create(&unfinished)
            .and_then(|mut file| {
                file.write_all(&text)?;
                file.sync_all()
            })
            .map_err(io_error(&unfinished))?;
        let mut attempt = 1;
        loop {
            match fs::rename(&unfinished, &path) {
                Ok(()) => return Ok(()),
                Err(err) if attempt < ATTEMPTS && is_in_use(&err) => {
                    attempt += 1;
                    thread::sleep(ATTEMPT_PAUSE);
                }
                Err(err) => return Err(io_error(&path)(err)),
            }
        }
    }

    pub(crate) fn read<T: DeserializeOwned>(
        &self,
        kind: &RecordKind,
        id: &str,
    ) -> Result<T, StateError> {
        if kind.number(id).is_none() {
            return Err(kind.not_found(id));
        }
        let path = self.file(kind, id);
        let text = match fs::read(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == ErrorKind::NotFound => return Err(kind.not_found(id)),
            Err(err) => return Err(io_error(&path)(err)),
        };
        // Its number is taken, but it was never written.
        if text.is_empty() {
            return Err(kind.not_found(id));
        }
        let broken = |err: serde_json::Error| StateError::Broken {
            path: path.clone(),
            detail: err.to_string(),
        };
        let VersionOnly { version } = serde_json::from_slice(&text).map_err(broken)?;
        if version != FORMAT_VERSION {
            return Err(StateError::UnknownVersion { path, version });
        }
        serde_json::from_slice(&text).map_err(broken)
    }

    pub(crate) fn newest_first(&self, kind: &RecordKind) -> Result<Vec<String>, StateError> {
        let numbers = self.numbers(kind)?;
        Ok(numbers.iter().rev().map(|n| kind.id(*n)).collect())
    }

    fn numbers(&self, kind: &RecordKind) -> Result<Vec<u64>, StateError> {
        let folder = self.path.join(kind.folder);
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(io_error(&folder)(err)),
        };
        let mut numbers = Vec::new();
        for entry in entries {
            let name = entry.map_err(io_error(&folder))?.file_name();
            let id = name.to_str().and_then(|name| name.strip_suffix(".json"));
            numbers.extend(id.and_then(|id| kind.number(id)));
        }
        numbers.sort_unstable();
        Ok(numbers)
    }

    /// Whether `id` was given to a record before, also when that one was removed since.
    pub(crate) fn was_made(&self, kind: &RecordKind, id: &str) -> Result<bool, StateError> {
        let newest = self.numbers(kind)?.last().copied();
        Ok(kind.number(id).is_some_and(|n| n > 0 && Some(n) <= newest))
    }

    /// `None` when another process is changing something.
    pub(crate) fn lock_for_change(&self) -> Result<Option<Lock>, StateError> {
        self.lock(LOCK_FILE)
    }

    /// Held only for a moment, and not the change lock: a ticket is also made and used while a
    /// run goes on.
    pub(crate) fn lock_tickets(&self) -> Result<Lock, StateError> {
        self.lock(TICKET_LOCK_FILE)?.ok_or_else(|| {
            io_error(&self.path.join(TICKET_LOCK_FILE))(ErrorKind::WouldBlock.into())
        })
    }

    /// For the yes window. `None` when there is one already.
    pub(crate) fn lock_window(&self) -> Result<Option<Lock>, StateError> {
        self.lock(WINDOW_LOCK_FILE)
    }

    /// For the one that opens the yes window. `None` when another process is opening one.
    pub(crate) fn lock_opening(&self) -> Result<Option<Lock>, StateError> {
        self.lock(OPENING_LOCK_FILE)
    }

    fn lock(&self, name: &str) -> Result<Option<Lock>, StateError> {
        fs::create_dir_all(&self.path).map_err(io_error(&self.path))?;
        let path = self.path.join(name);
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(io_error(&path))?;
        for attempt in 1..=ATTEMPTS {
            match file.try_lock() {
                Ok(()) => return Ok(Some(Lock { _file: file })),
                // It may only be `is_locked` that looks.
                Err(TryLockError::WouldBlock) if attempt < ATTEMPTS => {
                    thread::sleep(ATTEMPT_PAUSE);
                }
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(err)) => return Err(io_error(&path)(err)),
            }
        }
        Ok(None)
    }

    pub(crate) fn is_changing(&self) -> Result<bool, StateError> {
        self.is_locked(LOCK_FILE)
    }

    pub(crate) fn is_window_open(&self) -> Result<bool, StateError> {
        self.is_locked(WINDOW_LOCK_FILE)
    }

    fn is_locked(&self, name: &str) -> Result<bool, StateError> {
        let path = self.path.join(name);
        let file = match File::open(&path) {
            Ok(file) => file,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(io_error(&path)(err)),
        };
        match file.try_lock_shared() {
            Ok(()) => Ok(false),
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(err)) => Err(io_error(&path)(err)),
        }
    }
}

/// The folder that `CCLEAN_HOME` names.
pub(crate) fn cclean_home() -> Option<PathBuf> {
    env::var_os("CCLEAN_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
}

/// Whether Windows refused because a program uses the file (access denied, sharing violation).
pub(crate) fn is_in_use(err: &io::Error) -> bool {
    cfg!(windows) && matches!(err.raw_os_error(), Some(5 | 32))
}

/// Milliseconds since 1970, rounded up: a file written just before this moment is not later.
pub(crate) fn unix_ms(time: SystemTime) -> u64 {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_nanos().div_ceil(1_000_000)).unwrap_or(u64::MAX)
}
