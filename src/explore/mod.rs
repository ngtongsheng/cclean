//! What is in a folder, with the size of all that is below each entry. Changes nothing.

mod files;
mod refuse;
mod sizes;

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use serde::{Serialize, Serializer};

use crate::scan::{for_each_entry, is_link};

pub use files::{FoundFile, FoundFiles, ParseSizeError, find_files, parse_size};
pub use refuse::Refusals;
pub use sizes::FolderSizes;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    Folder,
    File,
    /// A symbolic link or a junction. It counts 0 bytes and is not followed.
    Link,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FolderEntry {
    #[serde(serialize_with = "lossy")]
    pub path: PathBuf,
    pub kind: EntryKind,
    pub bytes: u64,
}

/// A name that is not valid Unicode must not fail the whole document.
fn lossy<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&path.to_string_lossy())
}

/// What is directly in `folder`, the biggest first, then by path. Sizes of folders come from
/// `sizes`, sizes of files from the listing now.
pub fn list_folder(folder: &Path, sizes: &FolderSizes) -> io::Result<Vec<FolderEntry>> {
    let mut entries = Vec::new();
    // Entries that cannot be read are already counted by the reading of the sizes.
    for_each_entry(folder, |entry, meta| {
        let path = entry.path();
        let (kind, bytes) = if is_link(meta) {
            (EntryKind::Link, 0)
        } else if meta.is_dir() {
            (EntryKind::Folder, sizes.of(&path))
        } else {
            (EntryKind::File, meta.len())
        };
        entries.push(FolderEntry { path, kind, bytes });
    })?;
    entries.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
    Ok(entries)
}

/// Why a folder cannot be the start.
#[derive(Debug)]
pub enum StartError {
    Missing(PathBuf),
    File(PathBuf),
    /// With the folder or file that the link leads to, when there is one.
    Link {
        link: PathBuf,
        real: Option<PathBuf>,
    },
    Unreadable(PathBuf, io::Error),
}

/// The full path of the folder a person named: relative to the current folder, without `.` and
/// `..`, and a drive as `C:` as its root.
pub fn start_folder(named: &Path) -> Result<PathBuf, StartError> {
    let folder = full_path(named).map_err(|_| StartError::Missing(named.to_path_buf()))?;
    match fs::symlink_metadata(&folder) {
        Ok(meta) if is_link(&meta) => Err(StartError::Link {
            real: fs::canonicalize(&folder).ok().map(without_verbatim),
            link: folder,
        }),
        Ok(meta) if !meta.is_dir() => Err(StartError::File(folder)),
        Ok(_) => Ok(folder),
        Err(err) => Err(match err.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidFilename => {
                StartError::Missing(folder)
            }
            _ => StartError::Unreadable(folder, err),
        }),
    }
}

fn full_path(named: &Path) -> io::Result<PathBuf> {
    // Windows takes a bare drive as its current folder.
    if let [letter, b':'] = named.as_os_str().as_encoded_bytes()
        && letter.is_ascii_alphabetic()
    {
        return Ok(PathBuf::from(format!("{}:\\", char::from(*letter))));
    }
    // Collecting the parts drops a separator at the end, which would follow a link.
    Ok(std::path::absolute(named)?.components().collect())
}

/// `canonicalize` gives the `\\?\` form, which people do not type.
pub(crate) fn without_verbatim(path: PathBuf) -> PathBuf {
    let Some(text) = path.to_str() else {
        return path;
    };
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => path,
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::path::Path;

    use super::full_path;

    #[test]
    fn a_bare_drive_is_its_root_and_dots_are_resolved() {
        let full = |named| full_path(Path::new(named)).unwrap();

        assert_eq!(full("c:").as_os_str(), r"c:\");
        assert_eq!(full(r"C:\a\.\b\..\c\").as_os_str(), r"C:\a\c");
    }
}
