use std::fs;
use std::path::{Path, PathBuf};

use crate::scan::{find_files_below, is_link};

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

    let (files, _) = find_files_below(ai_root, SKIP_DIRS, |path, _| has_launcher_extension(path));
    let mut launchers: Vec<Launcher> = files
        .into_iter()
        .filter_map(|(path, _)| {
            let bytes = fs::read(&path).ok()?;
            Some(Launcher {
                path,
                text: String::from_utf8_lossy(&bytes).into_owned(),
            })
        })
        .collect();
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
        .filter(|launcher| {
            // The same test as the rewrite, so what is listed is what would change.
            repoint(&launcher.path, &launcher.text, &name, "") != launcher.text
        })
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

/// `text` with every word that names the file `name` replaced. Only the whole file name counts,
/// so `model.gguf` leaves `small-model.gguf` alone.
pub(crate) fn repoint(launcher: &Path, text: &str, name: &str, replacement: &str) -> String {
    let single_quotes = launcher
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("ps1"));
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if is_quote(byte, single_quotes) {
            let content_start = index + 1;
            let mut end = content_start;
            while end < bytes.len() && bytes[end] != byte {
                end += 1;
            }
            let content = &text[content_start..end];
            out.push(byte as char);
            match repointed(content, name, replacement) {
                Some(new) => out.push_str(&new),
                None => out.push_str(content),
            }
            if end < bytes.len() {
                out.push(byte as char);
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
            push_word(&mut out, &text[start..index], name, replacement);
        }
    }
    out
}

fn is_quote(byte: u8, single_quotes: bool) -> bool {
    byte == b'"' || (single_quotes && byte == b'\'')
}

/// A word without quotes may carry the punctuation of the script around the file name.
fn push_word(out: &mut String, word: &str, name: &str, replacement: &str) {
    if let Some(new) = repointed(word, name, replacement) {
        out.push_str(&new);
        return;
    }
    let after_head = word.trim_start_matches(['(', '\'']);
    let core = after_head.trim_end_matches([')', '\'', ';', ',', '^', '&', '|']);
    match repointed(core, name, replacement) {
        Some(new) => {
            out.push_str(&word[..word.len() - after_head.len()]);
            out.push_str(&new);
            out.push_str(&after_head[core.len()..]);
        }
        None => out.push_str(word),
    }
}

/// The new form of `value`, or `None` when it does not name the file. What stands before a
/// `=` is kept.
fn repointed(value: &str, name: &str, replacement: &str) -> Option<String> {
    if let Some(eq) = value.find('=') {
        let (prefix, rest) = value.split_at(eq + 1);
        if is_file(rest, name) {
            return Some(format!("{prefix}{replacement}"));
        }
    }
    is_file(value, name).then(|| replacement.to_owned())
}

/// Whether the file name at the end of `path` is `name`. Script variables such as `%~dp0` may
/// stand right before it.
fn is_file(path: &str, name: &str) -> bool {
    let mut file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    loop {
        if same_name(file, name) {
            return true;
        }
        let rest = if let Some(argument) = file.strip_prefix("%~") {
            argument
                .find(|c: char| c.is_ascii_digit())
                .map(|digit| &argument[digit + 1..])
        } else if let Some(variable) = file.strip_prefix('%') {
            variable.split_once('%').map(|(_, rest)| rest)
        } else {
            None
        };
        match rest {
            Some(rest) => file = rest,
            None => return false,
        }
    }
}

#[cfg(windows)]
fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

#[cfg(not(windows))]
fn same_name(a: &str, b: &str) -> bool {
    a == b
}
