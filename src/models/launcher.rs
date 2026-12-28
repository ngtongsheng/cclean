use std::fs;
use std::path::{Path, PathBuf};

use jwalk::WalkDir;

use crate::scan::{is_link, is_link_entry, is_skip_child_dir};

const SKIP_DIRS: &[&str] = &[".venv", ".git", "node_modules"];
const LAUNCHER_EXTENSIONS: &[&str] = &["bat", "cmd", "ps1"];

pub(crate) struct Launcher {
    path: PathBuf,
    text: String,
}

pub(crate) fn discover(ai_root: &Path) -> Vec<Launcher> {
    match fs::symlink_metadata(ai_root) {
        Ok(meta) => {
            if is_link(&meta) || !meta.is_dir() {
                return Vec::new();
            }
        }
        Err(_) => return Vec::new(),
    }

    let walker = WalkDir::new(ai_root)
        .skip_hidden(false)
        .follow_links(false)
        .process_read_dir(|_depth, _path, _state, children| {
            children.retain(|child| {
                let Ok(entry) = child else {
                    return true;
                };
                if entry.file_type().is_dir() && is_skip_child_dir(entry.file_name(), SKIP_DIRS) {
                    return false;
                }
                !is_link_entry(entry)
            });
        });

    let mut launchers = Vec::new();
    for entry in walker {
        let Ok(entry) = entry else {
            continue;
        };
        if entry.depth == 0 || !entry.file_type().is_file() {
            continue;
        }
        let entry_path = entry.path();
        if !has_launcher_extension(&entry_path) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&entry_path) else {
            continue;
        };
        if is_link(&meta) {
            continue;
        }
        let Ok(bytes) = fs::read(&entry_path) else {
            continue;
        };
        launchers.push(Launcher {
            path: entry_path,
            text: String::from_utf8_lossy(&bytes).into_owned(),
        });
    }
    launchers.sort_by(|a, b| a.path.cmp(&b.path));
    launchers
}

pub(crate) fn referencing(launchers: &[Launcher], model_path: &Path) -> Vec<PathBuf> {
    let Some(name) = model_path.file_name() else {
        return Vec::new();
    };
    let name = name.to_string_lossy();
    if name.is_empty() {
        return Vec::new();
    }
    let mut paths: Vec<PathBuf> = launchers
        .iter()
        .filter(|launcher| contains_name(&launcher.text, &name))
        .map(|launcher| launcher.path.clone())
        .collect();
    paths.sort();
    paths
}

fn has_launcher_extension(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    LAUNCHER_EXTENSIONS
        .iter()
        .any(|allowed| extension.eq_ignore_ascii_case(allowed))
}

#[cfg(windows)]
fn contains_name(text: &str, name: &str) -> bool {
    text.to_lowercase().contains(&name.to_lowercase())
}

#[cfg(not(windows))]
fn contains_name(text: &str, name: &str) -> bool {
    text.contains(name)
}
