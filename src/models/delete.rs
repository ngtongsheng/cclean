use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::clean::ProtectedPaths;
use crate::models::active::{normalize_path, paths_match};
use crate::models::launcher;
use crate::models::{
    LauncherUpdate, ModelClean, ModelCleanReport, ModelError, ModelFailure, ModelsReport,
};
use crate::scan::is_link;

pub(crate) const ACTIVE_ERROR: &str = "model is active; stop the process using it and try again";
const UNKNOWN_USE_ERROR: &str = "it is unknown whether a running program uses it, because the list of running programs could not be read";
const PROTECTED_ERROR: &str = "protected path";

pub fn delete_models(
    report: &ModelsReport,
    protected: &ProtectedPaths,
    selected: &[PathBuf],
    repoint_to: Option<&Path>,
    apply: bool,
) -> Result<ModelCleanReport, ModelError> {
    let current_dir = env::current_dir().ok();
    let normalized_catalog: Vec<PathBuf> = report
        .models
        .iter()
        .map(|model| normalize_path(&model.path, current_dir.as_deref()))
        .collect();

    let mut selected_indices: Vec<usize> = Vec::new();
    for path in selected {
        if has_engine_extension(path) || path_is_directory(path) {
            return Err(ModelError::UnknownModel(path.clone()));
        }
        let normalized = normalize_path(path, current_dir.as_deref());
        let Some(index) = normalized_catalog
            .iter()
            .position(|candidate| paths_match(candidate, &normalized))
        else {
            return Err(ModelError::UnknownModel(path.clone()));
        };
        if !selected_indices.contains(&index) {
            selected_indices.push(index);
        }
    }

    let repoint_index = match repoint_to {
        Some(path) => {
            let normalized = normalize_path(path, current_dir.as_deref());
            match normalized_catalog
                .iter()
                .position(|candidate| paths_match(candidate, &normalized))
            {
                Some(index) if !selected_indices.contains(&index) => Some(index),
                _ => return Err(ModelError::InvalidRepoint(path.to_path_buf())),
            }
        }
        None => None,
    };

    let total_bytes: u64 = selected_indices
        .iter()
        .map(|&index| report.models[index].bytes)
        .sum();
    let mut freed_bytes: u64 = 0;
    let mut failed: Vec<ModelFailure> = Vec::new();
    let mut models: Vec<ModelClean> = Vec::new();
    let mut launcher_updates: Vec<LauncherUpdate> = Vec::new();
    let mut backed_up_launchers: HashSet<PathBuf> = HashSet::new();

    for &index in &selected_indices {
        let model = &report.models[index];
        let mut clean = ModelClean {
            path: model.path.clone(),
            bytes: model.bytes,
            freed_bytes: 0,
        };

        if model.active != Some(false) {
            let reason = match model.active {
                Some(_) => ACTIVE_ERROR,
                None => UNKNOWN_USE_ERROR,
            };
            push_failure(&mut failed, &model.path, reason);
            models.push(clean);
            continue;
        }
        if protected.protects(&model.path) {
            push_failure(&mut failed, &model.path, PROTECTED_ERROR);
            models.push(clean);
            continue;
        }
        let meta = match fs::symlink_metadata(&model.path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == ErrorKind::NotFound => {
                push_failure(&mut failed, &model.path, "model file is missing");
                models.push(clean);
                continue;
            }
            Err(err) => {
                push_failure(&mut failed, &model.path, err.to_string());
                models.push(clean);
                continue;
            }
        };
        if is_link(&meta) {
            push_failure(&mut failed, &model.path, "path is a link");
            models.push(clean);
            continue;
        }
        if !meta.is_file() {
            push_failure(&mut failed, &model.path, "path is not a regular file");
            models.push(clean);
            continue;
        }

        let kept_index = if model.launchers.is_empty() {
            None
        } else if repoint_index.is_some() {
            repoint_index
        } else {
            let kept: Vec<usize> = (0..report.models.len())
                .filter(|candidate| !selected_indices.contains(candidate))
                .collect();
            match kept.as_slice() {
                [only] => Some(*only),
                _ => {
                    let reason = if kept.is_empty() {
                        "no kept model is available"
                    } else {
                        "more than one kept model is available"
                    };
                    let launchers = join_paths(&model.launchers);
                    push_failure(
                        &mut failed,
                        &model.path,
                        format!(
                            "cannot repoint launcher(s) {launchers} referencing {}: {reason}; pass --repoint-to",
                            model.path.display()
                        ),
                    );
                    models.push(clean);
                    continue;
                }
            }
        };

        let kept_path = kept_index.map(|kept_index| {
            let kept = &report.models[kept_index];
            let path = normalize_path(&kept.path, current_dir.as_deref());
            if path.is_absolute() {
                path
            } else {
                kept.path.clone()
            }
        });

        let updates: Vec<LauncherUpdate> = kept_path.as_ref().map_or_else(Vec::new, |kept| {
            model
                .launchers
                .iter()
                .map(|launcher| LauncherUpdate {
                    launcher: launcher.clone(),
                    backup: backup_path(launcher),
                    from: model.path.clone(),
                    to: kept.clone(),
                })
                .collect()
        });
        if !apply {
            launcher_updates.extend(updates);
            models.push(clean);
            continue;
        }

        let old = match repoint_launchers(&model.path, &updates, &mut backed_up_launchers) {
            Ok(old) => old,
            Err(reason) => {
                push_failure(&mut failed, &model.path, reason);
                models.push(clean);
                continue;
            }
        };

        match delete_file(&model.path) {
            Ok(()) => {
                clean.freed_bytes = meta.len();
                freed_bytes += clean.freed_bytes;
                launcher_updates.extend(updates);
            }
            Err(reason) => push_failure(&mut failed, &model.path, reason + &restore(&old)),
        }
        models.push(clean);
    }

    models.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    Ok(ModelCleanReport {
        applied: apply,
        total_bytes,
        freed_bytes,
        failed,
        models,
        launcher_updates,
    })
}

fn delete_file(path: &Path) -> Result<(), String> {
    fs::remove_file(path).map_err(|err| err.to_string())?;
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Ok(_) => Err("model file still exists after deletion".to_owned()),
        Err(err) => Err(err.to_string()),
    }
}

/// The bytes a launcher had before it was rewritten.
struct OldLauncher {
    path: PathBuf,
    bytes: Vec<u8>,
}

/// Rewrites the launchers of `updates`. When one of them fails, all have their old bytes again.
fn repoint_launchers(
    model: &Path,
    updates: &[LauncherUpdate],
    backed_up: &mut HashSet<PathBuf>,
) -> Result<Vec<OldLauncher>, String> {
    let name = model.file_name().unwrap_or_default().to_string_lossy();
    let mut old = Vec::new();
    for update in updates {
        if let Err(reason) = repoint_launcher(&name, update, backed_up, &mut old) {
            return Err(reason + &restore(&old));
        }
    }
    Ok(old)
}

fn repoint_launcher(
    name: &str,
    update: &LauncherUpdate,
    backed_up: &mut HashSet<PathBuf>,
    old: &mut Vec<OldLauncher>,
) -> Result<(), String> {
    let launcher = &update.launcher;
    let original = fs::read(launcher)
        .map_err(|err| format!("launcher {} could not be read: {err}", launcher.display()))?;
    let Ok(text) = std::str::from_utf8(&original) else {
        return Err(format!(
            "launcher {} is not valid UTF-8; model was not deleted",
            launcher.display()
        ));
    };
    if !backed_up.contains(launcher) {
        fs::write(&update.backup, &original).map_err(|err| {
            format!(
                "launcher backup {} could not be written: {err}",
                update.backup.display()
            )
        })?;
        backed_up.insert(launcher.clone());
    }
    let updated = launcher::repoint(launcher, text, name, &update.to.to_string_lossy());
    // Kept before the write, which can fail halfway.
    old.push(OldLauncher {
        path: launcher.clone(),
        bytes: original,
    });
    fs::write(launcher, updated).map_err(|err| {
        format!(
            "launcher {} could not be written: {err}",
            launcher.display()
        )
    })
}

/// Gives the launchers their old bytes. Returns what to add to the error for those that stayed
/// changed.
fn restore(old: &[OldLauncher]) -> String {
    let mut note = String::new();
    for launcher in old {
        if fs::read(&launcher.path).is_ok_and(|bytes| bytes == launcher.bytes) {
            continue;
        }
        if let Err(err) = fs::write(&launcher.path, &launcher.bytes) {
            note.push_str(&format!(
                "; launcher {} stays changed ({err}), its old text is in {}",
                launcher.path.display(),
                backup_path(&launcher.path).display()
            ));
        }
    }
    note
}

fn backup_path(launcher: &Path) -> PathBuf {
    let mut name = launcher.as_os_str().to_os_string();
    name.push(".bak");
    PathBuf::from(name)
}

fn has_engine_extension(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
        return false;
    };
    extension.eq_ignore_ascii_case("exe") || extension.eq_ignore_ascii_case("dll")
}

fn path_is_directory(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|meta| !is_link(&meta) && meta.is_dir())
        .unwrap_or(false)
}

fn join_paths(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn push_failure(failed: &mut Vec<ModelFailure>, path: &Path, error: impl Into<String>) {
    failed.push(ModelFailure {
        path: path.to_path_buf(),
        error: error.into(),
    });
}
