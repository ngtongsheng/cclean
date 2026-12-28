use std::collections::HashSet;
use std::env;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::clean::ProtectedPaths;
use crate::models::active::{normalize_path, paths_match};
use crate::models::{
    LauncherUpdate, ModelClean, ModelCleanReport, ModelError, ModelFailure, ModelFile, ModelsReport,
};
use crate::scan::is_link;

pub(crate) const ACTIVE_ERROR: &str = "model is active; stop the process using it and try again";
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

        if model.active {
            push_failure(&mut failed, &model.path, ACTIVE_ERROR);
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

        if !apply {
            if let Some(kept_path) = &kept_path {
                for launcher in &model.launchers {
                    launcher_updates.push(LauncherUpdate {
                        launcher: launcher.clone(),
                        backup: backup_path(launcher),
                        from: model.path.clone(),
                        to: kept_path.clone(),
                    });
                }
            }
            models.push(clean);
            continue;
        }

        if let Some(kept_path) = &kept_path
            && !model.launchers.is_empty()
            && !apply_launcher_updates(
                model,
                kept_path,
                &mut launcher_updates,
                &mut failed,
                &mut backed_up_launchers,
            )
        {
            models.push(clean);
            continue;
        }

        let removed_bytes = meta.len();
        match fs::remove_file(&model.path) {
            Ok(()) => match fs::symlink_metadata(&model.path) {
                Err(err) if err.kind() == ErrorKind::NotFound => {
                    clean.freed_bytes = removed_bytes;
                    freed_bytes += removed_bytes;
                }
                Ok(_) => push_failure(
                    &mut failed,
                    &model.path,
                    "model file still exists after deletion",
                ),
                Err(err) => push_failure(&mut failed, &model.path, err.to_string()),
            },
            Err(err) => push_failure(&mut failed, &model.path, err.to_string()),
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

fn apply_launcher_updates(
    model: &ModelFile,
    kept_path: &Path,
    updates: &mut Vec<LauncherUpdate>,
    failed: &mut Vec<ModelFailure>,
    backed_up_launchers: &mut HashSet<PathBuf>,
) -> bool {
    let Some(name) = model.path.file_name() else {
        return true;
    };
    let name = name.to_string_lossy();
    if name.is_empty() {
        return true;
    }

    for launcher in &model.launchers {
        let original = match fs::read(launcher) {
            Ok(bytes) => bytes,
            Err(err) => {
                push_failure(
                    failed,
                    &model.path,
                    format!("launcher {} could not be read: {err}", launcher.display()),
                );
                return false;
            }
        };
        let Ok(text) = std::str::from_utf8(&original) else {
            push_failure(
                failed,
                &model.path,
                format!(
                    "launcher {} is not valid UTF-8; model was not deleted",
                    launcher.display()
                ),
            );
            return false;
        };
        let backup = backup_path(launcher);
        if !backed_up_launchers.contains(launcher) {
            if let Err(err) = fs::write(&backup, &original) {
                push_failure(
                    failed,
                    &model.path,
                    format!(
                        "launcher backup {} could not be written: {err}",
                        backup.display()
                    ),
                );
                return false;
            }
            backed_up_launchers.insert(launcher.clone());
        }
        let updated = repoint_text(text, &name, kept_path, is_ps1_launcher(launcher));
        if let Err(err) = fs::write(launcher, updated.as_bytes()) {
            push_failure(
                failed,
                &model.path,
                format!(
                    "launcher {} could not be written: {err}",
                    launcher.display()
                ),
            );
            return false;
        }
        updates.push(LauncherUpdate {
            launcher: launcher.clone(),
            backup,
            from: model.path.clone(),
            to: kept_path.to_path_buf(),
        });
    }
    true
}

fn repoint_text(text: &str, deleted_name: &str, kept_path: &Path, single_quotes: bool) -> String {
    let replacement = kept_path.to_string_lossy();
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if is_quote(byte, single_quotes) {
            let quote = byte;
            let content_start = index + 1;
            let mut end = content_start;
            while end < bytes.len() && bytes[end] != quote {
                end += 1;
            }
            let content = &text[content_start..end];
            out.push(quote as char);
            push_repointed(&mut out, content, deleted_name, &replacement);
            if end < bytes.len() {
                out.push(quote as char);
                index = end + 1;
            } else {
                index = end;
            }
        } else if byte.is_ascii_whitespace() {
            out.push(byte as char);
            index += 1;
        } else {
            let start = index;
            while index < bytes.len()
                && !bytes[index].is_ascii_whitespace()
                && !is_quote(bytes[index], single_quotes)
            {
                index += 1;
            }
            let token = &text[start..index];
            push_repointed(&mut out, token, deleted_name, &replacement);
        }
    }
    out
}

fn is_quote(byte: u8, single_quotes: bool) -> bool {
    byte == b'"' || (single_quotes && byte == b'\'')
}

fn is_ps1_launcher(launcher: &Path) -> bool {
    launcher
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ps1"))
}

fn push_repointed(out: &mut String, value: &str, deleted_name: &str, replacement: &str) {
    if let Some(eq) = value.find('=') {
        let (prefix, rest) = value.split_at(eq + 1);
        if name_matches(rest, deleted_name) {
            out.push_str(prefix);
            out.push_str(replacement);
            return;
        }
    }
    if name_matches(value, deleted_name) {
        out.push_str(replacement);
    } else {
        out.push_str(value);
    }
}

#[cfg(windows)]
fn name_matches(token: &str, name: &str) -> bool {
    token.to_lowercase().contains(&name.to_lowercase())
}

#[cfg(not(windows))]
fn name_matches(token: &str, name: &str) -> bool {
    token.contains(name)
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
