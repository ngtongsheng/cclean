//! The icon and thumbnail caches. Explorer keeps them open and writes to them often, so they go
//! whatever their age. Only regular files with these names are deleted, never a link or a folder.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

use crate::clean::ProtectedPaths;
use crate::roots::Roots;
use crate::scan::is_link;

/// Below the local app data.
const FOLDER: [&str; 3] = ["Microsoft", "Windows", "Explorer"];
const PREFIXES: [&str; 2] = ["iconcache_", "thumbcache_"];
/// In the local app data itself.
const OLD_ICON_CACHE: &str = "IconCache.db";

pub(crate) struct CacheFile {
    pub path: PathBuf,
    pub bytes: u64,
}

/// What came of deleting the files.
#[derive(Default)]
pub(crate) struct Emptied {
    pub freed_bytes: u64,
    pub deleted_something: bool,
    /// The files that are still there, each with why.
    pub left: Vec<(PathBuf, String)>,
}

pub(crate) fn folder(roots: &Roots) -> PathBuf {
    FOLDER
        .iter()
        .fold(roots.local_appdata.clone(), |path, part| path.join(part))
}

/// The cache files that are there now.
pub(crate) fn files(roots: &Roots) -> io::Result<Vec<CacheFile>> {
    let mut files = Vec::new();
    files.extend(cache_file(roots.local_appdata.join(OLD_ICON_CACHE))?);
    let mut folder = roots.local_appdata.clone();
    for part in FOLDER {
        folder.push(part);
        match fs::symlink_metadata(&folder) {
            Ok(meta) if is_link(&meta) => {
                return Err(io::Error::other(format!("{} is a link", folder.display())));
            }
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(files),
            Err(err) => return Err(err),
        }
    }
    for entry in fs::read_dir(&folder)? {
        let entry = entry?;
        if is_cache_name(&entry.file_name().to_string_lossy()) {
            files.extend(cache_file(entry.path())?);
        }
    }
    Ok(files)
}

fn is_cache_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.ends_with(".db") && PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// `None` when there is no regular file at `path`.
fn cache_file(path: PathBuf) -> io::Result<Option<CacheFile>> {
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && !is_link(&meta) => Ok(Some(CacheFile {
            bytes: meta.len(),
            path,
        })),
        Ok(_) => Ok(None),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

pub(crate) fn empty(roots: &Roots, protected: &ProtectedPaths) -> io::Result<Emptied> {
    let mut emptied = Emptied::default();
    for file in files(roots)? {
        if protected.protects(&file.path) {
            emptied.left.push((file.path, "protected path".to_owned()));
            continue;
        }
        match fs::remove_file(&file.path) {
            Ok(()) => {
                emptied.deleted_something = true;
                if is_gone(&file.path) {
                    emptied.freed_bytes += file.bytes;
                }
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => emptied.left.push((file.path, err.to_string())),
        }
    }
    Ok(emptied)
}

fn is_gone(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|err| err.kind() == ErrorKind::NotFound)
}
