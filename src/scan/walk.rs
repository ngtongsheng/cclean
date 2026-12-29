use std::ffi::OsStr;
use std::fs::{self, DirEntry, Metadata};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use jwalk::rayon::{self, Scope};

use super::links::is_link;
use crate::target::{BuildFolder, Target};

/// What the files below one folder add up to.
#[derive(Debug, Default)]
pub(super) struct FolderSize {
    pub bytes: u64,
    /// Time of the newest file that could be read.
    pub newest: Option<SystemTime>,
    pub unreadable_dirs: u64,
}

impl FolderSize {
    fn add_file(&mut self, meta: &Metadata) {
        self.bytes += meta.len();
        self.newest = self.newest.max(meta.modified().ok());
    }

    fn add(&mut self, other: &Self) {
        self.bytes += other.bytes;
        self.newest = self.newest.max(other.newest);
        self.unreadable_dirs += other.unreadable_dirs;
    }
}

/// A kind of folder to look for in the project folders.
pub(super) struct NestedKind {
    pub target: &'static Target,
    pub kind: BuildFolder,
    /// False for a target that was not chosen: its folders are passed over, because what is
    /// inside them belongs to it.
    pub chosen: bool,
}

pub(super) struct NestedFolder {
    pub target: &'static Target,
    pub path: PathBuf,
    pub size: FolderSize,
}

struct NestedSearch<'a> {
    kinds: &'a [NestedKind],
    found: Mutex<Vec<(&'static Target, PathBuf, SharedSize)>>,
    unreadable_dirs: AtomicU64,
}

/// The size of one folder while several threads add to it.
type SharedSize = Arc<Mutex<FolderSize>>;

const PANICKED: &str = "no thread panicked during the walk";

pub(super) fn measure(dir: &Path, skip_child_dirs: &'static [&'static str]) -> FolderSize {
    let size = SharedSize::default();
    rayon::in_place_scope(|scope| {
        spawn_measure(scope, dir.to_path_buf(), skip_child_dirs, Arc::clone(&size));
    });
    std::mem::take(&mut *size.lock().expect(PANICKED))
}

/// Reads the folders below `roots` once and measures every folder that is proven to be one of `kinds`.
/// Also returns how many folders outside of these could not be read.
pub(super) fn find_nested(roots: &[PathBuf], kinds: &[NestedKind]) -> (Vec<NestedFolder>, u64) {
    let search = NestedSearch {
        kinds,
        found: Mutex::default(),
        unreadable_dirs: AtomicU64::new(0),
    };
    rayon::in_place_scope(|scope| {
        for root in roots {
            match fs::symlink_metadata(root) {
                Ok(meta) if is_link(&meta) || !meta.is_dir() => {}
                Ok(_) => spawn_search(scope, root.clone(), &search),
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(_) => {
                    search.unreadable_dirs.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    });

    let found = search.found.into_inner().expect(PANICKED);
    let folders = found
        .into_iter()
        .map(|(target, path, size)| NestedFolder {
            target,
            path,
            size: std::mem::take(&mut *size.lock().expect(PANICKED)),
        })
        .collect();
    (folders, search.unreadable_dirs.into_inner())
}

// Each folder is its own job and no job waits for another, so a deep tree cannot use up the stack.
fn spawn_measure<'s>(
    scope: &Scope<'s>,
    dir: PathBuf,
    skip_child_dirs: &'static [&'static str],
    size: SharedSize,
) {
    scope.spawn(move |scope| {
        let mut own = FolderSize::default();
        own.unreadable_dirs = for_each_child(&dir, |entry, meta| {
            if meta.is_file() {
                own.add_file(meta);
            } else if meta.is_dir() && !is_skip_child_dir(&entry.file_name(), skip_child_dirs) {
                spawn_measure(scope, entry.path(), &[], Arc::clone(&size));
            }
        });
        size.lock().expect(PANICKED).add(&own);
    });
}

fn spawn_search<'s>(scope: &Scope<'s>, dir: PathBuf, search: &'s NestedSearch<'s>) {
    scope.spawn(move |scope| {
        let unreadable = for_each_child(&dir, |entry, meta| {
            if !meta.is_dir() {
                return;
            }
            let path = entry.path();
            let nested = search
                .kinds
                .iter()
                .find(|nested| nested.kind.is_proven(&path));
            match nested {
                None => spawn_search(scope, path, search),
                Some(nested) if nested.chosen => {
                    let size = SharedSize::default();
                    search.found.lock().expect(PANICKED).push((
                        nested.target,
                        path.clone(),
                        Arc::clone(&size),
                    ));
                    spawn_measure(scope, path, &[], size);
                }
                Some(_) => {}
            }
        });
        search
            .unreadable_dirs
            .fetch_add(unreadable, Ordering::Relaxed);
    });
}

/// Visits what is directly in `dir`, except links and junctions. Returns how often reading
/// failed. On Windows the metadata comes with the directory listing and costs no extra call.
fn for_each_child(dir: &Path, mut visit: impl FnMut(&DirEntry, &Metadata)) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 1;
    };
    let mut unreadable = 0;
    for entry in entries {
        match entry.and_then(|entry| entry.metadata().map(|meta| (entry, meta))) {
            Ok((_, meta)) if is_link(&meta) => {}
            Ok((entry, meta)) => visit(&entry, &meta),
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(_) => unreadable += 1,
        }
    }
    unreadable
}

pub(crate) fn is_skip_child_dir(name: &OsStr, skip_child_dirs: &[&str]) -> bool {
    #[cfg(windows)]
    {
        let name = name.to_string_lossy();
        skip_child_dirs
            .iter()
            .any(|skip| name.eq_ignore_ascii_case(skip))
    }
    #[cfg(not(windows))]
    {
        skip_child_dirs.iter().any(|skip| name == OsStr::new(skip))
    }
}
