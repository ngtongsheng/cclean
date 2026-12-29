//! The Recycle Bin of all drives. Only this module knows how Windows is asked about it.

mod folder;
mod limits;
mod put_in;
#[cfg(windows)]
mod system;

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::scan::measure_entry;

pub use limits::can_take;
pub(crate) use limits::{measure, real_path};
pub use put_in::{PutIn, put_in};

/// Which bin there is, see `Roots::locate_folders`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecycleBin {
    /// That of Windows, on the real PC only.
    Pc,
    /// A test home: what is directly in this folder is in the bin, put in when last changed.
    Folder(PathBuf),
    None,
}

/// One file or folder in the bin.
#[derive(Debug)]
pub(crate) struct Entry {
    pub path: PathBuf,
    pub bytes: u64,
    pub unreadable_dirs: u64,
    pub put_in: Option<SystemTime>,
}

/// What emptying did.
pub(crate) struct Emptied {
    /// How many entries were in the bin before the plan was made.
    pub taken: usize,
    /// How many of them are still there.
    pub left: usize,
    pub freed_bytes: u64,
    /// Why Windows did not remove all of them, when it said so.
    pub error: Option<String>,
}

pub(crate) fn list(bin: &RecycleBin) -> Result<Vec<Entry>, String> {
    Ok(look(bin)?
        .into_iter()
        .map(|Listed { path, put_in, .. }| {
            let (bytes, unreadable_dirs) = measure_entry(&path);
            Entry {
                path,
                bytes,
                unreadable_dirs,
                put_in,
            }
        })
        .collect())
}

/// An entry before its size is known.
struct Listed {
    path: PathBuf,
    put_in: Option<SystemTime>,
    /// Where it was before. The folder of a test home does not know.
    original: Option<PathBuf>,
}

fn look(bin: &RecycleBin) -> Result<Vec<Listed>, String> {
    match bin {
        RecycleBin::Pc => system::list(),
        RecycleBin::Folder(folder) => folder::list(folder),
        RecycleBin::None => Ok(Vec::new()),
    }
}

/// Removes what was put in before the second in which the plan was made, and looks again to see
/// what is gone. The bin keeps whole seconds, so what came in that second stays.
pub(crate) fn empty(bin: &RecycleBin, made: SystemTime) -> Result<Emptied, String> {
    let made = seconds(made);
    let mut taken = list(bin)?;
    taken.retain(|entry| entry.put_in.is_some_and(|put_in| seconds(put_in) < made));
    let paths: Vec<PathBuf> = taken.iter().map(|entry| entry.path.clone()).collect();
    let error = remove(bin, &paths).err();

    let after = list(bin)?;
    let mut emptied = Emptied {
        taken: taken.len(),
        left: 0,
        freed_bytes: 0,
        error,
    };
    for entry in taken {
        let listed = after.iter().any(|other| other.path == entry.path);
        if listed || fs::symlink_metadata(&entry.path).is_ok() {
            emptied.left += 1;
            let (bytes, _) = measure_entry(&entry.path);
            emptied.freed_bytes += entry.bytes.saturating_sub(bytes);
        } else {
            emptied.freed_bytes += entry.bytes;
        }
    }
    Ok(emptied)
}

fn seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

fn remove(bin: &RecycleBin, paths: &[PathBuf]) -> Result<(), String> {
    match bin {
        RecycleBin::Pc => system::remove(paths),
        RecycleBin::Folder(_) => folder::remove(paths),
        RecycleBin::None => Ok(()),
    }
}

#[cfg(not(windows))]
mod system {
    use std::path::{Path, PathBuf};

    use super::Listed;

    const ONLY_WINDOWS: &str = "This works only on Windows.";

    pub(super) fn list() -> Result<Vec<Listed>, String> {
        Ok(Vec::new())
    }

    pub(super) fn remove(_paths: &[PathBuf]) -> Result<(), String> {
        Ok(())
    }

    pub(super) fn put_in(_path: &Path) -> Result<(), String> {
        Err(ONLY_WINDOWS.to_owned())
    }

    pub(super) fn limit(_path: &Path) -> Result<u64, String> {
        Err(ONLY_WINDOWS.to_owned())
    }
}
