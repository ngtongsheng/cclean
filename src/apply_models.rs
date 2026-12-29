//! The `ai-models` items of a plan. They go together, because which model the launchers can
//! point at depends on all models that are deleted.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::clean::{ProtectedPaths, is_newer};
use crate::history::{ItemResult, RunItem};
use crate::models::{
    LauncherUpdate, ModelCleanReport, ModelError, ModelsReport, delete_models, list_running_models,
    paths_match,
};
use crate::roots::Roots;
use crate::target::{AI_MODELS, Item, Source, source, targets};

pub(crate) struct ModelsOutcome {
    pub entries: Vec<RunItem>,
    pub launcher_updates: Vec<LauncherUpdate>,
    pub deleted_something: bool,
}

/// What deleting the models among `items` would do, or `None` when there is none. Changes
/// nothing. Models that are gone by now are left out.
pub fn preview_models(
    roots: &Roots,
    protected: &ProtectedPaths,
    items: &[Item],
    repoint_to: Option<&Path>,
) -> Result<Option<ModelCleanReport>, ModelError> {
    if !items.iter().any(|item| item.target == AI_MODELS) {
        return Ok(None);
    }
    let report = catalog(roots, items);
    let selected: Vec<PathBuf> = items
        .iter()
        .filter(|item| item.target == AI_MODELS && listed(&report, &item.path))
        .map(|item| item.path.clone())
        .collect();
    delete_models(&report, protected, &selected, repoint_to, false).map(Some)
}

/// The models there are now. A file that the same plan removes with a whole cache folder is
/// no model for a launcher to point at, unless it is itself chosen.
fn catalog(roots: &Roots, items: &[Item]) -> ModelsReport {
    let folders: Vec<PathBuf> = targets()
        .filter(|target| items.iter().any(|item| item.target == target.id))
        .flat_map(|target| match source(target, roots) {
            Some(Source::Root { path, .. }) => vec![path],
            Some(Source::Folders { paths, .. }) => paths,
            Some(Source::Leftovers) => items
                .iter()
                .filter(|item| item.target == target.id)
                .map(|item| item.path.clone())
                .collect(),
            Some(
                Source::Nested { .. }
                | Source::Installers { .. }
                | Source::RecycleBin { .. }
                | Source::Thing { .. },
            )
            | None => Vec::new(),
        })
        .collect();
    let removed = ProtectedPaths::new(folders);
    let mut report = list_running_models(roots);
    report.models.retain(|model| {
        !removed.protects(&model.path)
            || items
                .iter()
                .any(|item| item.target == AI_MODELS && paths_match(&item.path, &model.path))
    });
    report
}

fn listed(report: &ModelsReport, path: &Path) -> bool {
    report
        .models
        .iter()
        .any(|model| paths_match(&model.path, path))
}

/// Deletes the planned models. What uses a model is looked up here, right before the delete.
pub(crate) fn apply_models(
    roots: &Roots,
    protected: &ProtectedPaths,
    items: &[Item],
    repoint_to: Option<&Path>,
    made: SystemTime,
) -> ModelsOutcome {
    let mut report = catalog(roots, items);
    let mut entries = Vec::new();
    let mut selected = Vec::new();
    for item in items.iter().filter(|item| item.target == AI_MODELS) {
        if !listed(&report, &item.path) {
            entries.push(entry(
                &item.path,
                ItemResult::Skipped,
                0,
                Some("It is gone, or it is not something this target may clean.".to_owned()),
            ));
        } else if fs::symlink_metadata(&item.path).is_ok_and(|meta| is_newer(&meta, made)) {
            // It stays on disk but is not offered as the model to point launchers at.
            report
                .models
                .retain(|model| !paths_match(&model.path, &item.path));
            entries.push(entry(
                &item.path,
                ItemResult::Skipped,
                0,
                Some("changed after the plan was made".to_owned()),
            ));
        } else {
            selected.push(item.path.clone());
        }
    }

    let mut outcome = ModelsOutcome {
        entries,
        launcher_updates: Vec::new(),
        deleted_something: false,
    };
    if selected.is_empty() {
        return outcome;
    }
    match delete_models(&report, protected, &selected, repoint_to, true) {
        Ok(cleaned) => {
            for model in &cleaned.models {
                let error = cleaned
                    .failed
                    .iter()
                    .find(|failure| failure.path == model.path)
                    .map(|failure| failure.error.clone());
                let result = if error.is_none() {
                    outcome.deleted_something = true;
                    ItemResult::Done
                } else {
                    ItemResult::Failed
                };
                outcome
                    .entries
                    .push(entry(&model.path, result, model.freed_bytes, error));
            }
            outcome.launcher_updates = cleaned.launcher_updates;
        }
        Err(err) => outcome.entries.extend(
            selected
                .iter()
                .map(|path| entry(path, ItemResult::Failed, 0, Some(err.to_string()))),
        ),
    }
    outcome
}

fn entry(path: &Path, result: ItemResult, freed_bytes: u64, error: Option<String>) -> RunItem {
    RunItem {
        target: AI_MODELS.to_owned(),
        path: path.to_path_buf(),
        result,
        freed_bytes,
        freed_memory_bytes: None,
        recycled_bytes: None,
        error,
    }
}
