use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::apps::leftovers;
use crate::clean::inspect::{is_created_after, is_newer};
use crate::clean::protect::{ProtectedPaths, normalize_path};
use crate::roots::Roots;
use crate::scan::{is_link, is_skip_child_dir};
use crate::state::is_in_use;
use crate::target::{
    BuildFolder, DeleteOrder, Source, Target, is_old_installer, source, tool_cache,
};

pub(super) const PROTECTED_MESSAGE: &str = "protected path";

/// What may be deleted, and what came of it.
pub(crate) struct Deletion<'a> {
    protected: &'a ProtectedPaths,
    /// The files of cclean itself. They stay and are not reported.
    own_state: &'a ProtectedPaths,
    /// When the plan was made. Files that are newer stay, and so does what was created later.
    unchanged_since: SystemTime,
    /// Name of the file that goes before the rest of its folder, see `DeleteOrder::MarkFirst`.
    mark: Option<&'static str>,
    /// What should have gone but is still there. New files and the state of cclean are not in it.
    pub left: Vec<Left>,
    /// Size of the files that are really gone.
    pub freed_bytes: u64,
    pub deleted_something: bool,
}

pub(crate) struct Left {
    pub path: PathBuf,
    pub reason: LeftReason,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LeftReason {
    /// Changed after the plan was made.
    Changed,
    /// Windows says that a program uses it.
    InUse,
    /// Something that is still there may need it.
    StillNeeded,
    /// Protected, a link, or a delete that failed for another reason.
    Refused,
}

impl Left {
    pub(super) fn changed(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            reason: LeftReason::Changed,
            message: "changed after the plan was made".to_owned(),
        }
    }

    fn still_needed(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            reason: LeftReason::StillNeeded,
            message: "kept, because other files of this cache that can point to it are still there"
                .to_owned(),
        }
    }

    pub(super) fn refused(path: &Path, message: impl Into<String>) -> Self {
        Self {
            path: path.to_path_buf(),
            reason: LeftReason::Refused,
            message: message.into(),
        }
    }

    pub(super) fn from_error(path: &Path, err: &io::Error) -> Self {
        Self {
            path: path.to_path_buf(),
            reason: if is_in_use(err) {
                LeftReason::InUse
            } else {
                LeftReason::Refused
            },
            message: err.to_string(),
        }
    }
}

impl<'a> Deletion<'a> {
    /// For a saved plan made at `made`.
    pub(crate) fn of_plan(
        protected: &'a ProtectedPaths,
        own_state: &'a ProtectedPaths,
        made: SystemTime,
    ) -> Self {
        Self {
            protected,
            own_state,
            unchanged_since: made,
            mark: None,
            left: Vec::new(),
            freed_bytes: 0,
            deleted_something: false,
        }
    }

    fn refuse(&mut self, path: &Path, message: &str) {
        self.left.push(Left::refused(path, message));
    }

    fn fail(&mut self, path: &Path, err: &io::Error) {
        self.left.push(Left::from_error(path, err));
    }
}

pub(crate) fn delete_target(
    target: &Target,
    roots: &Roots,
    planned_paths: &[PathBuf],
    deletion: &mut Deletion<'_>,
) {
    let store = match tool_cache(target).map(|cache| cache.order) {
        Some(DeleteOrder::StoreLast(prefix)) => Some(prefix),
        Some(DeleteOrder::MarkFirst(mark)) => {
            deletion.mark = Some(mark);
            None
        }
        None => None,
    };
    match source(target, roots) {
        Some(Source::Root {
            path,
            skip_child_dirs,
        }) => delete_root_children(&path, skip_child_dirs, store, deletion),
        // A planned path counts only when the target lists that folder now.
        Some(Source::Folders { paths, .. }) => {
            for path in planned_paths {
                if paths.contains(path) {
                    delete_root_children(path, &[], store, deletion);
                } else if !is_gone(path) {
                    deletion.refuse(path, "not a cache folder of this target");
                }
            }
        }
        Some(Source::Nested {
            roots: search_roots,
            kind,
        }) => {
            for path in planned_paths {
                delete_nested(path, &search_roots, kind, deletion);
            }
        }
        Some(Source::Installers { folder }) => {
            for path in planned_paths {
                delete_installer(path, &folder, deletion);
            }
        }
        Some(Source::Leftovers) => {
            for path in planned_paths {
                delete_leftover(path, roots, deletion);
            }
        }
        // `apply` empties the bin itself: what is in it has no planned path.
        Some(Source::RecycleBin { .. } | Source::Thing { .. }) | None => {}
    }
}

/// The folders whose names start with `store` go last, and only when the rest is gone.
pub(crate) fn delete_root_children(
    root: &Path,
    skip_child_dirs: &[&str],
    store: Option<&str>,
    deletion: &mut Deletion<'_>,
) {
    let metadata = match fs::symlink_metadata(root) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == ErrorKind::NotFound => return,
        Err(err) => {
            deletion.fail(root, &err);
            return;
        }
    };
    if is_link(&metadata) {
        deletion.refuse(root, "root is a link");
        return;
    }
    if !metadata.is_dir() {
        deletion.refuse(root, "root is not a directory");
        return;
    }
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == ErrorKind::NotFound => return,
        Err(err) => {
            deletion.fail(root, &err);
            return;
        }
    };
    let mut stores = Vec::new();
    let mut rest_is_gone = true;
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => {
                deletion.fail(root, &err);
                rest_is_gone = false;
                continue;
            }
        };
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if is_dir && is_skip_child_dir(&entry.file_name(), skip_child_dirs) {
            continue;
        }
        let name = entry.file_name();
        if store.is_some_and(|store| name.to_string_lossy().starts_with(store)) {
            stores.push(entry.path());
        } else if !delete_path(&entry.path(), deletion) {
            rest_is_gone = false;
        }
    }
    for path in stores {
        if rest_is_gone {
            delete_path(&path, deletion);
        } else {
            deletion.left.push(Left::still_needed(&path));
        }
    }
}

fn delete_nested(
    path: &Path,
    search_roots: &[PathBuf],
    kind: BuildFolder,
    deletion: &mut Deletion<'_>,
) {
    if deletion.protected.protects(path) {
        deletion.refuse(path, PROTECTED_MESSAGE);
        return;
    }
    let normalized = normalize_path(path);
    let under_search_root = search_roots
        .iter()
        .any(|root| normalized.starts_with(normalize_path(root)));
    if !under_search_root {
        deletion.refuse(path, "path is outside the search roots");
        return;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return,
        Err(err) => {
            deletion.fail(path, &err);
            return;
        }
    };
    if is_link(&meta) {
        deletion.refuse(path, "path is a link");
        return;
    }
    if !meta.is_dir() {
        deletion.refuse(path, "path is not a directory");
        return;
    }
    if !kind.is_proven(path) {
        deletion.refuse(path, "directory does not match the category");
        return;
    }
    delete_path(path, deletion);
}

/// Deletes one planned file, when it still is what `folder` lists as an old installer.
fn delete_installer(path: &Path, folder: &Path, deletion: &mut Deletion<'_>) {
    if path.parent() != Some(folder) {
        deletion.refuse(path, "not directly in the Downloads folder");
        return;
    }
    if fs::symlink_metadata(folder).is_ok_and(|meta| is_link(&meta)) {
        deletion.refuse(path, "the Downloads folder is a link");
        return;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return,
        Err(err) => {
            deletion.fail(path, &err);
            return;
        }
    };
    if is_newer(&meta, deletion.unchanged_since) {
        deletion.left.push(Left::changed(path));
    } else if !is_old_installer(path, &meta, SystemTime::now()) {
        deletion.refuse(path, "not an old installer");
    } else {
        delete_path(path, deletion);
    }
}

/// Deletes one planned folder, when the history and the registry still prove that a removed app
/// left it behind.
fn delete_leftover(path: &Path, roots: &Roots, deletion: &mut Deletion<'_>) {
    let is_leftover = leftovers(roots).found.iter().any(|left| left.path == path);
    let since = deletion.unchanged_since;
    if !is_leftover {
        if !is_gone(path) {
            deletion.left.push(Left {
                message: "an installed app may use it now".to_owned(),
                ..Left::changed(path)
            });
        }
    } else if fs::symlink_metadata(path).is_ok_and(|meta| is_created_after(&meta, since)) {
        deletion.left.push(Left::changed(path));
    } else {
        delete_path(path, deletion);
    }
}

/// Whether `path` is gone now.
fn delete_path(path: &Path, deletion: &mut Deletion<'_>) -> bool {
    if deletion.own_state.protects(path) {
        return false;
    }
    if deletion.protected.protects(path) {
        deletion.refuse(path, PROTECTED_MESSAGE);
        return false;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return true,
        Err(err) => {
            deletion.fail(path, &err);
            return false;
        }
    };
    if is_link(&meta) {
        return false;
    }
    let since = deletion.unchanged_since;
    if is_created_after(&meta, since) {
        return false;
    }
    if meta.is_file() && is_newer(&meta, since) {
        deletion.left.push(Left::changed(path));
        return false;
    }
    if meta.is_file() {
        return match fs::remove_file(path) {
            Ok(()) => {
                deletion.deleted_something = true;
                if is_gone(path) {
                    deletion.freed_bytes += meta.len();
                }
                true
            }
            Err(err) if err.kind() == ErrorKind::NotFound => true,
            Err(err) => {
                deletion.fail(path, &err);
                false
            }
        };
    }
    if meta.is_dir() {
        if let Some(mark) = deletion.mark
            && !delete_path(&path.join(mark), deletion)
        {
            return false;
        }
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(err) if err.kind() == ErrorKind::NotFound => return true,
            Err(err) => {
                deletion.fail(path, &err);
                return false;
            }
        };
        let mut all_removed = true;
        for entry in entries {
            match entry {
                Ok(entry) => {
                    if !delete_path(&entry.path(), deletion) {
                        all_removed = false;
                    }
                }
                Err(err) => {
                    deletion.fail(path, &err);
                    all_removed = false;
                }
            }
        }
        if !all_removed {
            return false;
        }
        return match fs::remove_dir(path) {
            Ok(()) => {
                deletion.deleted_something = true;
                true
            }
            Err(err) if err.kind() == ErrorKind::NotFound => true,
            // Somebody put a new file in it just now, and new files stay.
            Err(err) if err.kind() == ErrorKind::DirectoryNotEmpty => false,
            Err(err) => {
                deletion.fail(path, &err);
                false
            }
        };
    }
    deletion.refuse(path, "unsupported file type");
    false
}

fn is_gone(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|err| err.kind() == ErrorKind::NotFound)
}
