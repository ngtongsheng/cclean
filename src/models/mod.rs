mod active;
mod delete;
mod discover;
mod launcher;

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, Serializer};

pub use active::{ProcessError, ProcessList, running_model_paths};
pub(crate) use active::{active_model_paths, model_programs, paths_match};
pub(crate) use delete::ACTIVE_ERROR;
pub use delete::delete_models;
pub use discover::list_models;
pub(crate) use discover::list_running_models;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelFile {
    pub path: PathBuf,
    pub bytes: u64,
    /// `None` when the running programs could not be read.
    pub active: Option<bool>,
    pub launchers: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelsReport {
    pub total_bytes: u64,
    pub skipped_dirs: u64,
    pub models: Vec<ModelFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelCleanReport {
    pub applied: bool,
    pub total_bytes: u64,
    pub freed_bytes: u64,
    pub failed: Vec<ModelFailure>,
    pub models: Vec<ModelClean>,
    pub launcher_updates: Vec<LauncherUpdate>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelFailure {
    pub path: PathBuf,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelClean {
    pub path: PathBuf,
    pub bytes: u64,
    pub freed_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LauncherUpdate {
    #[serde(serialize_with = "any_path")]
    pub launcher: PathBuf,
    #[serde(serialize_with = "any_path")]
    pub backup: PathBuf,
    #[serde(serialize_with = "any_path")]
    pub from: PathBuf,
    #[serde(serialize_with = "any_path")]
    pub to: PathBuf,
}

/// Serde refuses a path that is not valid Unicode, and a run must be saved all the same.
fn any_path<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&path.to_string_lossy())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    UnknownModel(PathBuf),
    InvalidRepoint(PathBuf),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownModel(path) => write!(
                f,
                "not a discovered model file: {}; list models with `cclean check ai-models`",
                path.display()
            ),
            Self::InvalidRepoint(path) => write!(
                f,
                "invalid --repoint-to target: {}; choose a discovered model that is not being deleted (see `cclean check ai-models`)",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ModelError {}
