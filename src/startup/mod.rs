//! What starts at sign-in, with the state that Task Manager and Settings show for it. Nothing is
//! changed here.

mod folder;
mod sources;

use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::roots::Roots;

/// Where an entry comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum StartupSource {
    /// A `Run` value of the user.
    User,
    /// The Startup folder of the user.
    Folder,
    /// A startup task of a Store app.
    Store,
    /// A `Run` value of the PC.
    Pc,
    /// A `Run` value of the PC for 32-bit programs.
    Pc32,
    /// The Startup folder of all users.
    PcFolder,
    /// A scheduled task with a logon trigger.
    Task,
}

impl StartupSource {
    fn prefix(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Folder => "folder",
            Self::Store => "store",
            Self::Pc => "pc",
            Self::Pc32 => "pc32",
            Self::PcFolder => "pc-folder",
            Self::Task => "task",
        }
    }

    /// Whether changing it needs admin rights.
    fn admin(self) -> bool {
        !matches!(self, Self::User | Self::Folder | Self::Store)
    }

    /// Whether it is an entry of the PC that may be a part of Windows.
    fn of_the_pc(self) -> bool {
        matches!(self, Self::Pc | Self::Pc32 | Self::PcFolder)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupState {
    On,
    Off,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartupEntry {
    pub id: String,
    pub name: String,
    pub source: StartupSource,
    /// None when it is not clear.
    pub program: Option<PathBuf>,
    pub state: StartupState,
    pub admin: bool,
    /// False when a policy decides.
    pub changeable: bool,
    /// Changes with the source, the name and what is run, not with the state.
    #[serde(skip)]
    pub digest: String,
}

#[derive(Debug, Default, Serialize)]
pub struct StartupList {
    /// On first, then off.
    pub entries: Vec<StartupEntry>,
    /// Parts of Windows, which are only counted.
    pub not_listed: u64,
    /// Sources, files of a Startup folder and tasks that could not be read.
    pub unreadable: u64,
}

pub fn list_startup(roots: &Roots) -> StartupList {
    let found = sources::read(roots);
    let mut list = StartupList {
        not_listed: found.unread_of_windows,
        unreadable: found.unreadable,
        ..StartupList::default()
    };
    for entry in found.entries {
        if is_part_of_windows(&entry, roots.windows.as_deref()) {
            list.not_listed += 1;
            continue;
        }
        let source = entry.source;
        list.entries.push(StartupEntry {
            id: format!("{}/{}", source.prefix(), entry.key),
            digest: digest(source, &entry.name, &entry.command),
            name: entry.name,
            source,
            program: entry.program,
            state: if entry.on {
                StartupState::On
            } else {
                StartupState::Off
            },
            admin: source.admin(),
            changeable: entry.changeable,
        });
    }
    list.entries
        .sort_by_cached_key(|entry| (entry.state, entry.name.to_lowercase(), entry.id.clone()));
    list
}

/// A task of Windows, or an entry of the PC whose program lies in the Windows folder.
fn is_part_of_windows(entry: &sources::Found, windows: Option<&Path>) -> bool {
    if entry.source == StartupSource::Task {
        return is_task_of_windows(&entry.name);
    }
    // A test home is named by its real path, which starts with `\\?\`.
    let plain = |path: &Path| {
        let text = path.to_string_lossy().to_lowercase();
        PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
    };
    entry.source.of_the_pc()
        && entry
            .program
            .as_deref()
            .zip(windows)
            .is_some_and(|(program, windows)| plain(program).starts_with(plain(windows)))
}

fn is_task_of_windows(name: &str) -> bool {
    name.to_lowercase().starts_with(r"\microsoft\")
}

fn digest(source: StartupSource, name: &str, command: &[u8]) -> String {
    let mut hasher = Sha256::new();
    // No name holds a zero, so the parts cannot run into each other.
    for part in [source.prefix().as_bytes(), name.as_bytes(), command] {
        hasher.update(part);
        hasher.update([0]);
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
