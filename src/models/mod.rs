mod active;
mod discover;
mod launcher;

use std::path::PathBuf;

use serde::Serialize;

pub use active::running_model_paths;
pub use discover::list_models;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelFile {
    pub path: PathBuf,
    pub bytes: u64,
    pub active: bool,
    pub launchers: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ModelsReport {
    pub total_bytes: u64,
    pub skipped_dirs: u64,
    pub models: Vec<ModelFile>,
}
