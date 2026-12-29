//! Whether the bin will take something. Windows can delete for good what its bin does not take, so
//! what is not known counts as a no.

use std::fs;
use std::path::{Path, PathBuf};

use super::{RecycleBin, folder, system};
use crate::explore::without_verbatim;
use crate::scan::{for_each_entry, is_link};

pub(super) const TURNED_OFF: &str = "The Recycle Bin of this drive is turned off.";

/// The old limit of Windows for a full path, which its bin still has.
const TOO_LONG: usize = 260;

/// What counts for the bin about a file or folder with all that is in it.
pub(crate) struct Contents {
    pub bytes: u64,
    /// Characters of the longest full path.
    pub longest_path: usize,
}

/// Whether the bin takes `path`, which has `bytes` in it and a longest full path of
/// `longest_path` characters. The error is a sentence that says why not. Changes nothing.
pub fn can_take(
    bin: &RecycleBin,
    path: &Path,
    bytes: u64,
    longest_path: usize,
) -> Result<(), String> {
    let path = real_path(path)?;
    let longest_path = longest_path.max(characters(&path));
    if longest_path >= TOO_LONG {
        return Err(format!(
            "A path in it has {longest_path} characters, and the Recycle Bin takes less than {TOO_LONG}."
        ));
    }
    let limit = match bin {
        RecycleBin::Pc => Some(system::limit(&path)?),
        RecycleBin::Folder(folder) => folder::limit(folder)?,
        RecycleBin::None => return Err("There is no Recycle Bin here.".to_owned()),
    };
    match limit {
        Some(limit) if bytes >= limit => Err(format!(
            "It has {bytes} bytes, and the Recycle Bin of this drive takes less than {limit}."
        )),
        _ => Ok(()),
    }
}

/// The path as Windows writes it, without links and short names: the length and the drive of
/// this one count, and the bin remembers it.
pub(crate) fn real_path(path: &Path) -> Result<PathBuf, String> {
    let read = |err| format!("It could not be read: {err}");
    let meta = fs::symlink_metadata(path).map_err(read)?;
    if is_link(&meta) {
        return Err("It is a link, or a cloud service manages it.".to_owned());
    }
    let real = without_verbatim(fs::canonicalize(path).map_err(read)?);
    if real.file_name().is_none() {
        return Err("It is a whole drive.".to_owned());
    }
    Ok(real)
}

/// Adds up what is in `path`. A link counts as itself and is not followed. Fails when something
/// cannot be read, because then the size is not known, and with the first reason that `refuse`
/// gives for something in it.
pub(crate) fn measure(
    path: &Path,
    refuse: impl Fn(&Path) -> Option<String>,
) -> Result<Contents, String> {
    let unreadable = |path: &Path| format!("{} could not be read.", path.display());
    let meta = fs::symlink_metadata(path).map_err(|_| unreadable(path))?;
    let mut contents = Contents {
        bytes: if meta.is_file() { meta.len() } else { 0 },
        longest_path: characters(path),
    };
    let mut folders = Vec::new();
    if meta.is_dir() {
        folders.push(path.to_path_buf());
    }
    while let Some(folder) = folders.pop() {
        let mut refused = None;
        let failed = for_each_entry(&folder, |entry, meta| {
            let path = entry.path();
            if refused.is_none() {
                refused = refuse(&path);
            }
            contents.longest_path = contents.longest_path.max(characters(&path));
            if meta.is_file() {
                contents.bytes += meta.len();
            } else if meta.is_dir() {
                if is_link(meta) {
                    refused = Some(format!("A cloud service manages {}.", path.display()));
                } else {
                    folders.push(path);
                }
            }
        });
        if !matches!(failed, Ok(0)) {
            return Err(unreadable(&folder));
        }
        if let Some(reason) = refused {
            return Err(reason);
        }
    }
    Ok(contents)
}

/// As Windows counts them.
fn characters(path: &Path) -> usize {
    path.to_string_lossy().encode_utf16().count()
}
