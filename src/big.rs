use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use jwalk::WalkDir;
use serde::Serialize;

use crate::scan::{is_link, is_link_entry};

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;
const GIB: u64 = 1024 * MIB;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BigFile {
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BigReport {
    pub roots: Vec<PathBuf>,
    pub min_bytes: u64,
    pub total_matches: u64,
    pub files: Vec<BigFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseSizeError {
    value: String,
}

impl fmt::Display for ParseSizeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid size {:?}: use bytes or an integer with K, M or G (for example 100M)",
            self.value
        )
    }
}

impl std::error::Error for ParseSizeError {}

pub fn parse_size(input: &str) -> Result<u64, ParseSizeError> {
    let trimmed = input.trim();
    let error = || ParseSizeError {
        value: input.to_owned(),
    };
    if trimmed.is_empty() || !trimmed.is_ascii() {
        return Err(error());
    }

    let digits_end = trimmed
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(trimmed.len());
    if digits_end == 0 {
        return Err(error());
    }
    let (number, suffix) = trimmed.split_at(digits_end);
    let value: u64 = number.parse().map_err(|_| error())?;
    let multiplier = match suffix.to_ascii_uppercase().as_str() {
        "" => 1,
        "K" | "KB" | "KIB" => KIB,
        "M" | "MB" | "MIB" => MIB,
        "G" | "GB" | "GIB" => GIB,
        _ => return Err(error()),
    };
    value.checked_mul(multiplier).ok_or_else(error)
}

pub fn find_big_files(roots: &[PathBuf], min_bytes: u64, limit: usize) -> BigReport {
    let mut matches = Vec::new();
    for root in roots {
        collect_root(root, min_bytes, &mut matches);
    }

    matches.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));

    let total_matches = matches.len() as u64;
    if limit != 0 && matches.len() > limit {
        matches.truncate(limit);
    }

    BigReport {
        roots: roots.to_vec(),
        min_bytes,
        total_matches,
        files: matches,
    }
}

fn collect_root(root: &Path, min_bytes: u64, matches: &mut Vec<BigFile>) {
    let Ok(meta) = fs::symlink_metadata(root) else {
        return;
    };
    if is_link(&meta) {
        return;
    }
    if meta.is_file() {
        let bytes = meta.len();
        if bytes >= min_bytes {
            matches.push(BigFile {
                path: root.to_path_buf(),
                bytes,
            });
        }
        return;
    }
    if !meta.is_dir() {
        return;
    }

    let walker = WalkDir::new(root)
        .skip_hidden(false)
        .follow_links(false)
        .process_read_dir(|_depth, _path, _state, children| {
            children.retain(|child| {
                let Ok(entry) = child else {
                    return true;
                };
                !is_link_entry(entry)
            });
        });

    for entry in walker {
        let Ok(entry) = entry else {
            continue;
        };
        if entry.depth == 0 || !entry.file_type().is_file() {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if is_link(&meta) || !meta.is_file() {
            continue;
        }
        let bytes = meta.len();
        if bytes >= min_bytes {
            matches.push(BigFile {
                path: entry.path(),
                bytes,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_size;

    #[test]
    fn parses_bytes_and_binary_suffixes() {
        assert_eq!(parse_size("0").unwrap(), 0);
        assert_eq!(parse_size("1024").unwrap(), 1024);
        assert_eq!(parse_size("1K").unwrap(), 1024);
        assert_eq!(parse_size("1k").unwrap(), 1024);
        assert_eq!(parse_size("1KB").unwrap(), 1024);
        assert_eq!(parse_size("1KiB").unwrap(), 1024);
        assert_eq!(parse_size("2M").unwrap(), 2 * 1024 * 1024);
        assert_eq!(parse_size("2mb").unwrap(), 2 * 1024 * 1024);
        assert_eq!(parse_size("2MiB").unwrap(), 2 * 1024 * 1024);
        assert_eq!(parse_size("1G").unwrap(), 1024 * 1024 * 1024);
        assert_eq!(parse_size("1gb").unwrap(), 1024 * 1024 * 1024);
        assert_eq!(parse_size("1GiB").unwrap(), 1024 * 1024 * 1024);
    }

    #[test]
    fn rejects_bad_sizes() {
        for bad in [
            "",
            " ",
            "abc",
            "1.5M",
            "1T",
            "-1",
            "1 M",
            "1K2",
            "999999999999999999999999",
            "18446744073709551615G",
        ] {
            assert!(parse_size(bad).is_err(), "accepted {bad:?}");
        }
    }
}
