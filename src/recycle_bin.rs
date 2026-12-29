//! The Recycle Bin of all drives. Only this file knows how Windows is asked about it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::scan::{is_link, measure_entry};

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
    let found = match bin {
        RecycleBin::Pc => system::list()?,
        RecycleBin::Folder(folder) => list_folder(folder)?,
        RecycleBin::None => Vec::new(),
    };
    Ok(found
        .into_iter()
        .map(|(path, put_in)| {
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
        RecycleBin::Folder(_) => remove_from_folder(paths),
        RecycleBin::None => Ok(()),
    }
}

type Listed = (PathBuf, Option<SystemTime>);

fn list_folder(folder: &Path) -> Result<Vec<Listed>, String> {
    match fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() && !is_link(&meta) => {}
        _ => return Ok(Vec::new()),
    }
    let read = |err: std::io::Error| err.to_string();
    fs::read_dir(folder)
        .map_err(read)?
        .map(|entry| {
            let entry = entry.map_err(read)?;
            let put_in = entry.metadata().and_then(|meta| meta.modified()).ok();
            Ok((entry.path(), put_in))
        })
        .collect()
}

fn remove_from_folder(paths: &[PathBuf]) -> Result<(), String> {
    let mut first_error = None;
    for path in paths {
        let removed = fs::symlink_metadata(path).and_then(|meta| {
            if !meta.is_dir() && !is_link(&meta) {
                fs::remove_file(path)
            } else if is_link(&meta) {
                // The link goes, not what it points to.
                fs::remove_dir(path).or_else(|_| fs::remove_file(path))
            } else {
                fs::remove_dir_all(path)
            }
        });
        if let Err(err) = removed {
            first_error.get_or_insert(err.to_string());
        }
    }
    first_error.map_or(Ok(()), Err)
}

#[cfg(windows)]
mod system {
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    use trash::TrashItem;
    use trash::os_limited;

    use super::Listed;

    pub(super) fn list() -> Result<Vec<Listed>, String> {
        Ok(items()?
            .into_iter()
            .map(|item| {
                let put_in = u64::try_from(item.time_deleted)
                    .ok()
                    .map(|secs| UNIX_EPOCH + Duration::from_secs(secs));
                (PathBuf::from(item.id), put_in)
            })
            .collect())
    }

    pub(super) fn remove(paths: &[PathBuf]) -> Result<(), String> {
        let mut chosen = items()?;
        chosen.retain(|item| paths.iter().any(|path| path.as_os_str() == item.id));
        os_limited::purge_all(&chosen).map_err(|err| err.to_string())
    }

    fn items() -> Result<Vec<TrashItem>, String> {
        os_limited::list().map_err(|err| err.to_string())
    }
}

#[cfg(not(windows))]
mod system {
    use std::path::PathBuf;

    use super::Listed;

    pub(super) fn list() -> Result<Vec<Listed>, String> {
        Ok(Vec::new())
    }

    pub(super) fn remove(_paths: &[PathBuf]) -> Result<(), String> {
        Ok(())
    }
}
