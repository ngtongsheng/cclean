use std::ffi::OsStr;
use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use jwalk::{DirEntry, WalkDir};
use serde::{Deserialize, Serialize};

use crate::roots::Roots;
use crate::target::{Source, Target, is_nested_match, source, targets};

/// The grouping that the `scan` and `clean` commands print. It goes away with `scan`; the
/// approval of an item replaces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Safe,
    Ask,
    Dev,
}

impl Kind {
    pub fn of(target: &Target) -> Self {
        match target.id {
            "temp" | "crashdumps" | "dxcache" | "npm-cache" | "agent-browser" => Self::Safe,
            "cargo-target" | "node-modules" | "pnpm-store" => Self::Dev,
            _ => Self::Ask,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategorySize {
    pub id: &'static str,
    pub title: &'static str,
    pub kind: Kind,
    pub bytes: u64,
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScanReport {
    pub total_bytes: u64,
    pub skipped_dirs: u64,
    pub categories: Vec<CategorySize>,
}

pub fn scan(roots: &Roots) -> ScanReport {
    let ids: Vec<&str> = targets().map(|target| target.id).collect();
    scan_selected(roots, &ids)
}

pub fn scan_selected(roots: &Roots, ids: &[&str]) -> ScanReport {
    let mut skipped_dirs = 0;
    let categories: Vec<CategorySize> = targets()
        .filter(|target| ids.contains(&target.id))
        .map(|target| measure(target, roots, &mut skipped_dirs))
        .collect();
    let total_bytes = categories.iter().map(|category| category.bytes).sum();
    ScanReport {
        total_bytes,
        skipped_dirs,
        categories,
    }
}

fn other_nested_dir_names(target: &Target, roots: &Roots) -> Vec<String> {
    targets()
        .filter(|other| other.id != target.id)
        .filter_map(|other| match source(other, roots) {
            Some(Source::Nested { dir_name, .. }) => Some(dir_name.to_owned()),
            _ => None,
        })
        .collect()
}

fn measure(target: &Target, roots: &Roots, skipped_dirs: &mut u64) -> CategorySize {
    let mut bytes = 0;
    let mut paths = Vec::new();

    match source(target, roots) {
        Some(Source::Root {
            path,
            skip_child_dirs,
        }) => match fs::symlink_metadata(&path) {
            Ok(meta) => {
                paths.push(path.clone());
                if !is_link(&meta) && meta.is_dir() {
                    bytes = sum_dir(&path, skip_child_dirs, skipped_dirs);
                }
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(_) => *skipped_dirs += 1,
        },
        Some(Source::Nested {
            roots: search_roots,
            dir_name,
        }) => {
            let other_dir_names = other_nested_dir_names(target, roots);
            for search_root in search_roots {
                let found = discover(&search_root, dir_name, &other_dir_names, skipped_dirs);
                for dir in found {
                    bytes += sum_dir(&dir, &[], skipped_dirs);
                    paths.push(dir);
                }
            }
            paths.sort();
        }
        None => {}
    }

    CategorySize {
        id: target.id,
        title: target.title,
        kind: Kind::of(target),
        bytes,
        paths,
    }
}

fn discover(
    root: &Path,
    dir_name: &str,
    other_dir_names: &[String],
    skipped_dirs: &mut u64,
) -> Vec<PathBuf> {
    match fs::symlink_metadata(root) {
        Ok(meta) => {
            if is_link(&meta) || !meta.is_dir() {
                return Vec::new();
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(_) => {
            *skipped_dirs += 1;
            return Vec::new();
        }
    }

    let found = Arc::new(Mutex::new(Vec::new()));
    let found_in_walk = Arc::clone(&found);
    let needle = dir_name.to_owned();
    let others = other_dir_names.to_vec();
    let walker = WalkDir::new(root)
        .skip_hidden(false)
        .follow_links(false)
        .process_read_dir(move |_depth, _path, _state, children| {
            children.retain(|child| {
                let Ok(entry) = child else {
                    return true;
                };
                if is_link_entry(entry) {
                    return false;
                }
                if entry.file_type().is_dir() {
                    let path = entry.path();
                    if is_nested_match(&needle, &path) {
                        if let Ok(mut dirs) = found_in_walk.lock() {
                            dirs.push(path);
                        }
                        return false;
                    }
                    if others.iter().any(|other| is_nested_match(other, &path)) {
                        return false;
                    }
                }
                true
            });
        });

    for entry in walker {
        match entry {
            Ok(entry) => {
                if entry.read_children_error.is_some() {
                    *skipped_dirs += 1;
                }
            }
            Err(_) => *skipped_dirs += 1,
        }
    }

    let mut dirs = found.lock().map(|dirs| dirs.clone()).unwrap_or_default();
    dirs.sort();
    dirs
}

fn sum_dir(dir: &Path, skip_child_dirs: &'static [&'static str], skipped_dirs: &mut u64) -> u64 {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if is_link(&meta) || !meta.is_dir() {
                return 0;
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => return 0,
        Err(_) => {
            *skipped_dirs += 1;
            return 0;
        }
    }

    let walker = WalkDir::new(dir)
        .skip_hidden(false)
        .follow_links(false)
        .process_read_dir(move |depth, _path, _state, children| {
            let root_children = depth == Some(0);
            children.retain(|child| {
                let Ok(entry) = child else {
                    return true;
                };
                if root_children
                    && entry.file_type().is_dir()
                    && is_skip_child_dir(entry.file_name(), skip_child_dirs)
                {
                    return false;
                }
                !is_link_entry(entry)
            });
        });

    let mut bytes = 0;
    for entry in walker {
        match entry {
            Ok(entry) => {
                if entry.read_children_error.is_some() {
                    *skipped_dirs += 1;
                    continue;
                }
                if entry.depth == 0 || entry.file_type().is_dir() {
                    continue;
                }
                let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                    continue;
                };
                if is_link(&meta) {
                    continue;
                }
                if meta.is_file() {
                    bytes += meta.len();
                }
            }
            Err(_) => *skipped_dirs += 1,
        }
    }
    bytes
}

pub(crate) fn is_skip_child_dir(name: &OsStr, skip_child_dirs: &[&str]) -> bool {
    #[cfg(windows)]
    {
        let name = name.to_string_lossy();
        skip_child_dirs
            .iter()
            .any(|skip| name.eq_ignore_ascii_case(skip))
    }
    #[cfg(not(windows))]
    {
        skip_child_dirs.iter().any(|skip| name == OsStr::new(skip))
    }
}

pub(crate) fn is_link_entry(entry: &DirEntry<((), ())>) -> bool {
    if entry.file_type().is_symlink() {
        return true;
    }
    if entry.file_type().is_dir() {
        return fs::symlink_metadata(entry.path())
            .map(|meta| is_link(&meta))
            .unwrap_or(false);
    }
    false
}

pub(crate) fn is_link(meta: &Metadata) -> bool {
    meta.file_type().is_symlink() || is_reparse_point(meta)
}

#[cfg(windows)]
fn is_reparse_point(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_meta: &Metadata) -> bool {
    false
}
