//! Old installers in Downloads: files directly in the folder, each its own item.

use std::fs::{self, Metadata};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::scan::is_link;

const OLD_AFTER: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Types that are only used to install something.
const PACKAGES: &[&str] = &["msi", "msix", "msixbundle", "appx", "appxbundle"];

/// A program counts only when its name says that it installs.
const PROGRAM_NAMES: &[&str] = &["setup", "install"];

/// It holds "install", and such a program removes something.
const NOT_A_PROGRAM_NAME: &str = "uninstall";

fn is_installer_name(path: &Path) -> bool {
    let lower = |part: Option<&std::ffi::OsStr>| {
        part.map(|part| part.to_string_lossy().to_ascii_lowercase())
    };
    let Some(kind) = lower(path.extension()) else {
        return false;
    };
    if kind == "exe" {
        return lower(path.file_stem()).is_some_and(|name| {
            !name.contains(NOT_A_PROGRAM_NAME)
                && PROGRAM_NAMES.iter().any(|part| name.contains(part))
        });
    }
    PACKAGES.contains(&kind.as_str())
}

/// Whether the file at `path`, with what `fs::symlink_metadata` says about it, is an old installer
/// now. A copied file keeps its time of change, so the later of the two times counts, and an
/// unknown time or one in the future means not old.
pub(crate) fn is_old_installer(path: &Path, meta: &Metadata, now: SystemTime) -> bool {
    let (Ok(created), Ok(changed)) = (meta.created(), meta.modified()) else {
        return false;
    };
    meta.is_file()
        && !is_link(meta)
        && is_installer_name(path)
        && now
            .duration_since(created.max(changed))
            .is_ok_and(|age| age >= OLD_AFTER)
}

pub(crate) struct Installer {
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
}

/// The old installers directly in `folder`, and how many places could not be looked into. A
/// folder that is a link is passed over, because what it leads to may be protected.
pub(crate) fn old_installers(folder: &Path, now: SystemTime) -> (Vec<Installer>, u64) {
    let unread = |err: &std::io::Error| u64::from(err.kind() != ErrorKind::NotFound);
    match fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() && !is_link(&meta) => {}
        Ok(_) => return (Vec::new(), 0),
        Err(err) => return (Vec::new(), unread(&err)),
    }
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(err) => return (Vec::new(), unread(&err)),
    };
    let mut found = Vec::new();
    let mut unreadable = 0;
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(_) => {
                unreadable += 1;
                continue;
            }
        };
        if !is_installer_name(&path) {
            continue;
        }
        // The directory listing can show an old time for a file that is still being written.
        match fs::symlink_metadata(&path) {
            Ok(meta) if is_old_installer(&path, &meta, now) => found.push(Installer {
                bytes: meta.len(),
                modified: meta.modified().ok(),
                path,
            }),
            Ok(_) => {}
            Err(err) => unreadable += unread(&err),
        }
    }
    (found, unreadable)
}
