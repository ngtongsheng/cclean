use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::path::Path;
use std::time::SystemTime;

use super::delete::{Left, PROTECTED_MESSAGE};
use super::protect::ProtectedPaths;
use crate::scan::is_link;

/// Checks before the first delete that nobody uses the folder `dir`: nothing in it changed
/// after `since`, no program holds a file in it, and nothing in it is protected. Returns the
/// time of its newest file, or the first thing in the way.
///
/// The times come from the files themselves, because the directory listing of Windows can show
/// an old time for a file that is still open for writing.
pub(crate) fn inspect_unused(
    dir: &Path,
    since: SystemTime,
    protected: &ProtectedPaths,
) -> Result<Option<SystemTime>, Left> {
    let mut newest = None;
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let failed = |err: io::Error| Left::from_error(&folder, &err);
        let meta = fs::symlink_metadata(&folder).map_err(failed)?;
        if is_newer(&meta, since) {
            return Err(Left::changed(&folder));
        }
        for entry in fs::read_dir(&folder).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            let path = entry.path();
            if protected.protects(&path) {
                return Err(Left::refused(&path, PROTECTED_MESSAGE));
            }
            let failed = |err: io::Error| Left::from_error(&path, &err);
            let listed = entry.metadata().map_err(failed)?;
            if is_link(&listed) {
                continue;
            }
            if listed.is_dir() {
                folders.push(path);
                continue;
            }
            let meta = open_as_for_delete(&path, &listed)
                .and_then(|file| file.metadata())
                .map_err(failed)?;
            if is_newer(&meta, since) {
                return Err(Left::changed(&path));
            }
            newest = newest.max(meta.modified().ok());
        }
    }
    Ok(newest)
}

/// Whether it was changed or created after `since`. A copied file keeps its old time of change,
/// so both count.
pub(super) fn is_newer(meta: &Metadata, since: SystemTime) -> bool {
    is_created_after(meta, since) || meta.modified().map_or(true, |modified| modified > since)
}

/// False on a file system that does not know the time of creation.
pub(super) fn is_created_after(meta: &Metadata, since: SystemTime) -> bool {
    meta.created().is_ok_and(|created| created > since)
}

/// Asks for the rights that a delete needs and changes nothing. It fails when a program holds
/// the file. Windows refuses to write to a program or library that is running, which is the only
/// sign of it before a delete fails; a read-only file cannot be asked that way.
#[cfg(windows)]
fn open_as_for_delete(path: &Path, listed: &Metadata) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;

    const DELETE: u32 = 0x0001_0000;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_WRITE_DATA: u32 = 0x2;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    let mut access = DELETE | FILE_READ_ATTRIBUTES;
    if !listed.permissions().readonly() {
        access |= FILE_WRITE_DATA;
    }
    OpenOptions::new()
        .access_mode(access)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
}

#[cfg(not(windows))]
fn open_as_for_delete(path: &Path, _listed: &Metadata) -> io::Result<File> {
    OpenOptions::new().read(true).open(path)
}
