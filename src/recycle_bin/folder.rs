//! The folder that stands for the Recycle Bin in a test home.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::Listed;
use crate::scan::is_link;

/// The size in bytes from which the bin takes nothing, or `off`. Without the file there is none.
const LIMITS: &str = "stand-ins/recycle-limits.txt";
/// While it exists, what is put in vanishes.
const LOST: &str = "stand-ins/recycle-lost.txt";

pub(super) fn list(folder: &Path) -> Result<Vec<Listed>, String> {
    match fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() && !is_link(&meta) => {}
        _ => return Ok(Vec::new()),
    }
    let read = |err: io::Error| err.to_string();
    fs::read_dir(folder)
        .map_err(read)?
        .map(|entry| {
            let entry = entry.map_err(read)?;
            Ok(Listed {
                path: entry.path(),
                put_in: entry.metadata().and_then(|meta| meta.modified()).ok(),
                original: None,
            })
        })
        .collect()
}

pub(super) fn remove(paths: &[PathBuf]) -> Result<(), String> {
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

/// Below how many bytes something must stay, if there is a limit.
pub(super) fn limit(folder: &Path) -> Result<Option<u64>, String> {
    match fs::read_to_string(stand_in(folder, LIMITS)) {
        Ok(text) if text.trim() == "off" => Err(super::limits::TURNED_OFF.to_owned()),
        Ok(text) => text
            .trim()
            .parse()
            .map(Some)
            .map_err(|_| format!("{LIMITS} has no size in it.")),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(format!("{LIMITS}: {err}")),
    }
}

pub(super) fn put_in(folder: &Path, path: &Path) -> Result<(), String> {
    let moved = |err: io::Error| err.to_string();
    fs::create_dir_all(folder).map_err(moved)?;
    // A move keeps the time of the last change, and here that is the time it was put in.
    set_changed(path, SystemTime::now()).map_err(moved)?;
    let entry = free_name(folder, path);
    fs::rename(path, &entry).map_err(moved)?;
    if stand_in(folder, LOST).exists() {
        remove(&[entry])?;
    }
    Ok(())
}

fn stand_in(folder: &Path, name: &str) -> PathBuf {
    folder.with_file_name("").join(name)
}

/// The name of `path` in `folder`, with a number when it is taken.
fn free_name(folder: &Path, path: &Path) -> PathBuf {
    let is_free = |entry: &PathBuf| fs::symlink_metadata(entry).is_err();
    let part = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_os_string();
    let same = folder.join(part(path.file_name()));
    if is_free(&same) {
        return same;
    }
    (2_u64..)
        .map(|number| {
            let mut name = part(path.file_stem());
            name.push(format!(" ({number})"));
            if let Some(extension) = path.extension() {
                name.push(".");
                name.push(extension);
            }
            folder.join(name)
        })
        .find(is_free)
        .expect("a folder has fewer entries than there are numbers")
}

#[cfg(windows)]
pub(super) fn set_changed(path: &Path, time: SystemTime) -> io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;

    const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
    /// Without it Windows opens no folder.
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    fs::OpenOptions::new()
        .access_mode(FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?
        .set_modified(time)
}

#[cfg(not(windows))]
pub(super) fn set_changed(path: &Path, time: SystemTime) -> io::Result<()> {
    fs::File::open(path)?.set_modified(time)
}
