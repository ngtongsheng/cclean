//! The biggest files at any depth below a folder. Changes nothing.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use jwalk::rayon::{self, Scope};
use serde::Serialize;

use super::lossy;
use crate::scan::{for_each_entry, is_link};

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;
const GIB: u64 = 1024 * MIB;
const PANICKED: &str = "a reading thread panicked";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FoundFile {
    #[serde(serialize_with = "lossy")]
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundFiles {
    /// The biggest first, then by path.
    pub files: Vec<FoundFile>,
    /// How many folders could not be read, the start included.
    pub skipped_dirs: u64,
}

struct Search {
    min_bytes: u64,
    found: Mutex<Vec<FoundFile>>,
    unreadable: AtomicU64,
}

/// Every file of at least `min_bytes` below `start`. No link or junction below it is followed.
pub fn find_files(start: &Path, min_bytes: u64) -> FoundFiles {
    let search = Search {
        min_bytes,
        found: Mutex::default(),
        unreadable: AtomicU64::new(0),
    };
    rayon::in_place_scope(|scope| spawn_folder(scope, start.to_path_buf(), &search));
    let mut files = search.found.into_inner().expect(PANICKED);
    files.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    FoundFiles {
        files,
        skipped_dirs: search.unreadable.into_inner(),
    }
}

// Each folder is its own job, as in the walk of the sizes.
fn spawn_folder<'s>(scope: &Scope<'s>, dir: PathBuf, search: &'s Search) {
    scope.spawn(move |scope| {
        let failed = for_each_entry(&dir, |entry, meta| {
            if is_link(meta) {
                return;
            }
            if meta.is_dir() {
                spawn_folder(scope, entry.path(), search);
            } else if meta.is_file() && meta.len() >= search.min_bytes {
                let file = FoundFile {
                    path: entry.path(),
                    bytes: meta.len(),
                };
                search.found.lock().expect(PANICKED).push(file);
            }
        })
        .unwrap_or(1);
        search.unreadable.fetch_add(failed, Ordering::Relaxed);
    });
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
