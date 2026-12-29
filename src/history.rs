use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, Serializer};

use crate::apps::AutostartCopy;
use crate::debloat::SettingChange;
use crate::models::LauncherUpdate;
use crate::startup::StartupState;
use crate::state::{RUNS, StateError, StateFolder};

/// What one `apply` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub run: String,
    pub plan: String,
    /// The run whose settings this one put back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_of: Option<String>,
    pub state: RunState,
    /// Milliseconds since 1970.
    pub started_at_ms: u64,
    pub ended_at_ms: Option<u64>,
    /// Size of the files that are really gone.
    pub freed_bytes: u64,
    /// One entry for each item of the plan. After it comes one for each file in the item that
    /// was skipped or failed.
    pub items: Vec<RunItem>,
    /// Scripts that now point at another model, and where the old text of each was saved.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub launcher_updates: Vec<LauncherUpdate>,
    /// The apps to remove. Saved before the first uninstaller starts, because one can restart
    /// the PC, and the registry no longer has an app that is gone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps: Vec<RemovedApp>,
    /// The autostart entries as they were, each saved before it was removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_autostart: Vec<AutostartCopy>,
    /// The Windows settings with their old and new values, each saved before its first value was written.
    /// One is here too when writing it failed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_settings: Vec<ChangedSetting>,
    /// The Store apps to remove, each saved before its removal. One is here too when that failed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed_store_apps: Vec<RemovedStoreApp>,
    /// The switched startup entries, each saved before the switch was written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed_startup: Vec<ChangedStartup>,
}

/// A startup entry that the run was to switch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedStartup {
    pub target: String,
    pub id: String,
    pub name: String,
    /// Stands for what the entry starts.
    pub digest: String,
    pub from: StartupState,
    pub to: StartupState,
}

/// A Store app that the run was to remove.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedStoreApp {
    pub target: String,
    pub family: String,
    /// The full name, with the version.
    pub package: String,
}

/// The values of a Windows setting that the run was to change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedSetting {
    pub target: String,
    pub values: Vec<SettingChange>,
}

/// What is known about an app before its uninstaller starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemovedApp {
    /// As in the plan: `user/`, `pc/` or `pc32/` and the key.
    pub id: String,
    pub name: String,
    /// The name of its registry key.
    pub key: String,
    pub folder: Option<PathBuf>,
    /// `None` when a program of Windows removes it.
    pub uninstaller_folder: Option<PathBuf>,
    /// What it leaves behind is not listed either.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub entertainment: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Running,
    Done,
    /// Something failed and something was deleted or changed.
    Partial,
    /// Something failed and nothing was deleted or changed.
    Failed,
    /// Its process ended before the run did.
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunItem {
    pub target: String,
    #[serde(serialize_with = "any_path")]
    pub path: PathBuf,
    pub result: ItemResult,
    pub freed_bytes: u64,
    /// Only for a closed program: the memory that it used, never a part of `freed_bytes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub freed_memory_bytes: Option<u64>,
    /// Only for what went to the Recycle Bin: its size, never a part of `freed_bytes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recycled_bytes: Option<u64>,
    /// Why it was skipped or failed, or for a removed app that Windows wants a restart.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemResult {
    Done,
    Skipped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct History {
    /// Newest first.
    pub runs: Vec<Run>,
    /// Files of runs that are damaged or have an unknown format version.
    pub unreadable: Vec<PathBuf>,
}

/// Serde refuses a path that is not valid Unicode. One such file must not stop the record of a
/// run that already deleted others.
fn any_path<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&path.to_string_lossy())
}

pub fn history(state: &StateFolder) -> Result<History, StateError> {
    let mut history = History {
        runs: Vec::new(),
        unreadable: Vec::new(),
    };
    for id in state.newest_first(&RUNS)? {
        match read_run(state, &id) {
            Ok(run) => history.runs.push(run),
            // It was removed as too old, or its first save has not happened.
            Err(StateError::NotFound { .. }) => {}
            Err(StateError::Broken { path, .. } | StateError::UnknownVersion { path, .. }) => {
                history.unreadable.push(path);
            }
            Err(err @ StateError::Io { .. }) => return Err(err),
        }
    }
    Ok(history)
}

pub fn read_run(state: &StateFolder, id: &str) -> Result<Run, StateError> {
    let run: Run = state.read(&RUNS, id)?;
    if run.state != RunState::Running || state.is_changing()? {
        return Ok(run);
    }
    // The run may have ended normally between the two looks.
    let mut run: Run = state.read(&RUNS, id)?;
    if run.state == RunState::Running {
        run.state = RunState::Interrupted;
    }
    Ok(run)
}

/// The run that goes on now, if its first save has happened.
pub(crate) fn running_run(state: &StateFolder) -> Result<Option<String>, StateError> {
    let runs = history(state)?.runs;
    Ok(runs
        .into_iter()
        .find(|run| run.state == RunState::Running)
        .map(|run| run.run))
}

/// Writes down that older runs were cut off. Only for the holder of the change lock: while it
/// is held, a run without an end looks like it is still going on.
pub(crate) fn close_interrupted(state: &StateFolder) -> Result<(), StateError> {
    for mut run in history(state)?.runs {
        if run.state == RunState::Running {
            run.state = RunState::Interrupted;
            save_run(state, &run)?;
        }
    }
    Ok(())
}

pub(crate) fn save_run(state: &StateFolder, run: &Run) -> Result<(), StateError> {
    state.write(&RUNS, &run.run, run)
}
