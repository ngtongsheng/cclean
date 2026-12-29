use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::scan::measure_folders;

/// The size of a folder and of every folder below it, from one reading, without the files.
#[derive(Debug, PartialEq, Eq)]
pub struct FolderSizes {
    bytes: HashMap<PathBuf, u64>,
    skipped_dirs: u64,
}

impl FolderSizes {
    /// Reads everything below `start`. No link or junction below it is followed.
    pub fn read(start: &Path) -> Self {
        Self::read_telling(start, &|_, _| {})
    }

    /// The same, and after each folder says how many folders and bytes it has read. Many threads
    /// call `tell`.
    pub fn read_telling(start: &Path, tell: &(dyn Fn(u64, u64) + Sync)) -> Self {
        let (bytes, skipped_dirs) = measure_folders(start, tell);
        Self {
            bytes,
            skipped_dirs,
        }
    }

    /// The bytes of all that is in `folder`, which is `start` or a path that `list_folder` gave.
    /// 0 for a folder that was not there during the reading.
    pub fn of(&self, folder: &Path) -> u64 {
        self.bytes.get(folder).copied().unwrap_or(0)
    }

    /// How many folders could not be read, the start included.
    pub fn skipped_dirs(&self) -> u64 {
        self.skipped_dirs
    }
}
