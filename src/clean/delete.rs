use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::categories::{Category, Roots, Source, source};
use crate::clean::CleanFailure;
use crate::clean::protect::{ProtectedPaths, normalize_path};
use crate::scan::{is_link, is_skip_child_dir};

const PROTECTED_MESSAGE: &str = "protected path";

pub(crate) fn delete_category(
    category: &Category,
    roots: &Roots,
    protected: &ProtectedPaths,
    planned_paths: &[PathBuf],
    failures: &mut Vec<CleanFailure>,
) {
    match source(category, roots) {
        Some(Source::Root {
            path,
            skip_child_dirs,
        }) => delete_root_children(&path, skip_child_dirs, protected, failures),
        Some(Source::Nested {
            roots: search_roots,
            dir_name,
        }) => {
            for path in planned_paths {
                delete_nested(path, &search_roots, dir_name, protected, failures);
            }
        }
        None => {}
    }
}

fn delete_root_children(
    root: &Path,
    skip_child_dirs: &[&str],
    protected: &ProtectedPaths,
    failures: &mut Vec<CleanFailure>,
) {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == ErrorKind::NotFound => return,
        Err(err) => {
            push_failure(failures, root, err.to_string());
            return;
        }
    };
    if is_link(&metadata) {
        push_failure(failures, root, "root is a link");
        return;
    }
    if !metadata.is_dir() {
        push_failure(failures, root, "root is not a directory");
        return;
    }
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return,
        Err(err) => {
            push_failure(failures, root, err.to_string());
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                push_failure(failures, root, err.to_string());
                continue;
            }
        };
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if is_dir && is_skip_child_dir(&entry.file_name(), skip_child_dirs) {
            continue;
        }
        delete_path(&entry.path(), protected, failures);
    }
}

fn delete_nested(
    path: &Path,
    search_roots: &[PathBuf],
    dir_name: &str,
    protected: &ProtectedPaths,
    failures: &mut Vec<CleanFailure>,
) {
    if protected.protects(path) {
        push_failure(failures, path, PROTECTED_MESSAGE);
        return;
    }
    let normalized = normalize_path(path);
    let under_search_root = search_roots
        .iter()
        .any(|root| normalized.starts_with(normalize_path(root)));
    if !under_search_root {
        push_failure(failures, path, "path is outside the search roots");
        return;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return,
        Err(err) => {
            push_failure(failures, path, err.to_string());
            return;
        }
    };
    if is_link(&meta) {
        push_failure(failures, path, "path is a link");
        return;
    }
    if !meta.is_dir() {
        push_failure(failures, path, "path is not a directory");
        return;
    }
    if path.file_name() != Some(OsStr::new(dir_name)) {
        push_failure(failures, path, "directory name does not match");
        return;
    }
    delete_path(path, protected, failures);
}

fn delete_path(path: &Path, protected: &ProtectedPaths, failures: &mut Vec<CleanFailure>) -> bool {
    if protected.protects(path) {
        push_failure(failures, path, PROTECTED_MESSAGE);
        return false;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return true,
        Err(err) => {
            push_failure(failures, path, err.to_string());
            return false;
        }
    };
    if is_link(&meta) {
        return false;
    }
    if meta.is_file() {
        return match fs::remove_file(path) {
            Ok(()) => true,
            Err(err) if err.kind() == ErrorKind::NotFound => true,
            Err(err) => {
                push_failure(failures, path, err.to_string());
                false
            }
        };
    }
    if meta.is_dir() {
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(err) if err.kind() == ErrorKind::NotFound => return true,
            Err(err) => {
                push_failure(failures, path, err.to_string());
                return false;
            }
        };
        let mut all_removed = true;
        for entry in entries {
            match entry {
                Ok(entry) => {
                    if !delete_path(&entry.path(), protected, failures) {
                        all_removed = false;
                    }
                }
                Err(err) => {
                    push_failure(failures, path, err.to_string());
                    all_removed = false;
                }
            }
        }
        if !all_removed {
            return false;
        }
        return match fs::remove_dir(path) {
            Ok(()) => true,
            Err(err) if err.kind() == ErrorKind::NotFound => true,
            Err(err) => {
                push_failure(failures, path, err.to_string());
                false
            }
        };
    }
    push_failure(failures, path, "unsupported file type");
    false
}

fn push_failure(failures: &mut Vec<CleanFailure>, path: &Path, error: impl Into<String>) {
    failures.push(CleanFailure {
        path: path.to_path_buf(),
        error: error.into(),
    });
}
