mod links;
mod walk;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::SystemTime;

use crate::apps::leftovers;
use crate::models::list_running_models;
use crate::recycle_bin::{self, RecycleBin};
use crate::roots::Roots;
use crate::target::{
    AI_MODELS, Approval, Item, ModelUse, Source, Target, approval, old_installers, source, targets,
};

pub(crate) use links::is_link;
use walk::{FolderSize, NestedKind};
pub(crate) use walk::{find_files_below, for_each_entry, is_skip_child_dir, measure_folders};

/// What a scan found, in the order of `targets()` and then by path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Findings {
    pub items: Vec<Item>,
    pub skipped_dirs: u64,
}

/// Sent each time the scan is done with one target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub finished: &'static Target,
    /// Bytes of all targets finished so far.
    pub bytes: u64,
}

/// One piece of a scan that runs on its own.
enum Search {
    Folder {
        target: &'static Target,
        path: PathBuf,
        skip_child_dirs: &'static [&'static str],
    },
    /// The folders of one target, so that it is reported as finished once.
    Folders {
        target: &'static Target,
        paths: Vec<PathBuf>,
        unreadable_dirs: u64,
    },
    /// All nested targets together, so that the project folders are read once.
    Nested {
        roots: Vec<PathBuf>,
        kinds: Vec<NestedKind>,
    },
    Models {
        target: &'static Target,
        roots: Roots,
    },
    Installers {
        target: &'static Target,
        folder: PathBuf,
        now: SystemTime,
    },
    Leftovers {
        target: &'static Target,
        roots: Roots,
    },
    RecycleBin {
        target: &'static Target,
        bin: RecycleBin,
    },
    Thing {
        target: &'static Target,
        name: &'static str,
    },
}

struct SearchResult {
    finished: Vec<&'static Target>,
    found: Vec<Found>,
    skipped_dirs: u64,
}

struct Found {
    target: &'static Target,
    path: PathBuf,
    size: FolderSize,
    model: Option<ModelUse>,
    /// Why this one item asks, when the target alone does not say it.
    reason: Option<String>,
    unlisted: bool,
    /// See `Item::autostart`.
    autostart: Option<String>,
}

impl Found {
    fn without_model(target: &'static Target, path: PathBuf, size: FolderSize) -> Self {
        Self {
            target,
            path,
            size,
            model: None,
            reason: None,
            unlisted: false,
            autostart: None,
        }
    }
}

/// Finds the items of the targets named in `ids` and reads only the folders these need. `now`
/// decides whether an item is old enough to be free. `on_progress` runs on the calling thread.
pub fn find_items(
    roots: &Roots,
    ids: &[&str],
    now: SystemTime,
    mut on_progress: impl FnMut(Progress),
) -> Findings {
    let mut found = Vec::new();
    let mut skipped_dirs = 0;
    let mut bytes = 0;

    thread::scope(|threads| {
        let (sender, results) = mpsc::channel();
        for search in searches(roots, ids, now) {
            let sender = sender.clone();
            threads.spawn(move || {
                // Fails only when `on_progress` panicked, and then nobody needs the result.
                let _ = sender.send(search.run());
            });
        }
        drop(sender);

        for result in results {
            skipped_dirs += result.skipped_dirs;
            for finished in result.finished {
                bytes += result
                    .found
                    .iter()
                    .filter(|found| found.target.id == finished.id && !found.unlisted)
                    .map(|found| found.size.bytes)
                    .sum::<u64>();
                on_progress(Progress { finished, bytes });
            }
            found.extend(result.found);
        }
    });

    let mut items = Vec::with_capacity(found.len());
    for target in targets() {
        let start = items.len();
        items.extend(
            found
                .iter()
                .filter(|found| found.target.id == target.id)
                .map(|found| item(found, now)),
        );
        items[start..].sort_by(|a: &Item, b: &Item| a.path.cmp(&b.path));
    }
    Findings {
        items,
        skipped_dirs,
    }
}

fn item(found: &Found, now: SystemTime) -> Item {
    let Found {
        target,
        path,
        size,
        model,
        reason,
        unlisted,
        autostart,
    } = found;
    // A folder that could not be read may hold a newer file.
    let newest = size.newest.filter(|_| size.unreadable_dirs == 0);
    Item {
        target: target.id.to_owned(),
        path: path.clone(),
        bytes: size.bytes,
        newest,
        unlisted: *unlisted,
        approval: match reason {
            Some(reason) => Approval::Ask {
                reason: reason.clone(),
            },
            None => approval(target, newest, now),
        },
        model: model.clone(),
        app: None,
        autostart: autostart.clone(),
        change: Vec::new(),
        package: None,
        startup: None,
    }
}

fn searches(roots: &Roots, ids: &[&str], now: SystemTime) -> Vec<Search> {
    let mut searches = Vec::new();
    let mut nested_roots = Vec::new();
    let mut kinds = Vec::new();
    for target in targets() {
        let chosen = ids.contains(&target.id);
        if target.id == AI_MODELS && chosen {
            searches.push(Search::Models {
                target,
                roots: roots.clone(),
            });
        }
        match source(target, roots) {
            Some(Source::Root {
                path,
                skip_child_dirs,
            }) if chosen => searches.push(Search::Folder {
                target,
                path,
                skip_child_dirs,
            }),
            Some(Source::Folders {
                paths,
                unreadable_dirs,
            }) if chosen => searches.push(Search::Folders {
                target,
                paths,
                unreadable_dirs,
            }),
            Some(Source::Nested { roots, kind }) => {
                if chosen {
                    nested_roots.extend(roots);
                }
                kinds.push(NestedKind {
                    target,
                    kind,
                    chosen,
                });
            }
            Some(Source::Installers { folder }) if chosen => {
                searches.push(Search::Installers {
                    target,
                    folder,
                    now,
                });
            }
            Some(Source::Leftovers) if chosen => {
                searches.push(Search::Leftovers {
                    target,
                    roots: roots.clone(),
                });
            }
            Some(Source::RecycleBin { bin }) if chosen => {
                searches.push(Search::RecycleBin { target, bin });
            }
            Some(Source::Thing { name }) if chosen => {
                searches.push(Search::Thing { target, name });
            }
            _ => {}
        }
    }
    nested_roots.sort();
    nested_roots.dedup();
    if !nested_roots.is_empty() {
        searches.push(Search::Nested {
            roots: nested_roots,
            kinds,
        });
    }
    searches
}

impl Search {
    fn run(self) -> SearchResult {
        match self {
            Self::Folder {
                target,
                path,
                skip_child_dirs,
            } => {
                let (found, skipped_dirs) = folder(target, path, skip_child_dirs);
                SearchResult {
                    finished: vec![target],
                    found: found.into_iter().collect(),
                    skipped_dirs,
                }
            }
            Self::Folders {
                target,
                paths,
                unreadable_dirs,
            } => {
                let mut result = SearchResult {
                    finished: vec![target],
                    found: Vec::new(),
                    skipped_dirs: unreadable_dirs,
                };
                for path in paths {
                    let (found, skipped_dirs) = folder(target, path, &[]);
                    result.found.extend(found);
                    result.skipped_dirs += skipped_dirs;
                }
                result
            }
            Self::Nested { roots, kinds } => {
                let (folders, unreadable_dirs) = walk::find_nested(&roots, &kinds);
                let inside: u64 = folders
                    .iter()
                    .map(|folder| folder.size.unreadable_dirs)
                    .sum();
                SearchResult {
                    finished: kinds
                        .iter()
                        .filter(|kind| kind.chosen)
                        .map(|kind| kind.target)
                        .collect(),
                    found: folders
                        .into_iter()
                        .map(|folder| Found::without_model(folder.target, folder.path, folder.size))
                        .collect(),
                    skipped_dirs: unreadable_dirs + inside,
                }
            }
            Self::Models { target, roots } => models(target, &roots),
            Self::Installers {
                target,
                folder,
                now,
            } => installers(target, &folder, now),
            Self::Leftovers { target, roots } => left_folders(target, &roots),
            Self::RecycleBin { target, bin } => recycle_bin_item(target, &bin),
            Self::Thing { target, name } => SearchResult {
                finished: vec![target],
                found: vec![Found::without_model(
                    target,
                    name.into(),
                    FolderSize::default(),
                )],
                skipped_dirs: 0,
            },
        }
    }
}

/// What is in the folder at `path`, when it is there, and how many folders could not be read.
fn folder(
    target: &'static Target,
    path: PathBuf,
    skip_child_dirs: &'static [&'static str],
) -> (Option<Found>, u64) {
    let size = match fs::symlink_metadata(&path) {
        Ok(meta) if is_link(&meta) || !meta.is_dir() => FolderSize::default(),
        Ok(_) => walk::measure(&path, skip_child_dirs),
        Err(err) if err.kind() == ErrorKind::NotFound => return (None, 0),
        Err(_) => return (None, 1),
    };
    let skipped_dirs = size.unreadable_dirs;
    (Some(Found::without_model(target, path, size)), skipped_dirs)
}

/// The bytes of a file or of everything in a folder, and how many folders could not be read. A
/// link counts nothing and is not entered.
pub(crate) fn measure_entry(path: &Path) -> (u64, u64) {
    match fs::symlink_metadata(path) {
        Ok(meta) if is_link(&meta) => (0, 0),
        Ok(meta) if meta.is_dir() => {
            let size = walk::measure(path, &[]);
            (size.bytes, size.unreadable_dirs)
        }
        Ok(meta) => (meta.len(), 0),
        Err(err) if err.kind() == ErrorKind::NotFound => (0, 0),
        Err(_) => (0, 1),
    }
}

/// The whole bin as one item, when something is in it.
fn recycle_bin_item(target: &'static Target, bin: &RecycleBin) -> SearchResult {
    let (entries, unlisted) = match recycle_bin::list(bin) {
        Ok(entries) => (entries, 0),
        Err(_) => (Vec::new(), 1),
    };
    let size = FolderSize {
        bytes: entries.iter().map(|entry| entry.bytes).sum(),
        newest: entries.iter().filter_map(|entry| entry.put_in).max(),
        unreadable_dirs: entries.iter().map(|entry| entry.unreadable_dirs).sum(),
    };
    let skipped_dirs = unlisted + size.unreadable_dirs;
    let found = (!entries.is_empty())
        .then(|| Found::without_model(target, "Recycle Bin".into(), size))
        .into_iter()
        .collect();
    SearchResult {
        finished: vec![target],
        found,
        skipped_dirs,
    }
}

fn installers(target: &'static Target, folder: &Path, now: SystemTime) -> SearchResult {
    let (installers, skipped_dirs) = old_installers(folder, now);
    let found = installers
        .into_iter()
        .map(|installer| {
            let size = FolderSize {
                bytes: installer.bytes,
                newest: installer.modified,
                unreadable_dirs: 0,
            };
            Found::without_model(target, installer.path, size)
        })
        .collect();
    SearchResult {
        finished: vec![target],
        found,
        skipped_dirs,
    }
}

fn left_folders(target: &'static Target, roots: &Roots) -> SearchResult {
    let leftovers = leftovers(roots);
    let mut result = SearchResult {
        finished: vec![target],
        found: Vec::new(),
        skipped_dirs: leftovers.unreadable,
    };
    for leftover in leftovers.found {
        let (found, skipped_dirs) = folder(target, leftover.path, &[]);
        result.skipped_dirs += skipped_dirs;
        result.found.extend(found.map(|found| Found {
            reason: Some(format!(
                "{} left it behind when it was removed. It can hold your settings and files, and \
                 nothing in it can be brought back.",
                leftover.left_by
            )),
            unlisted: leftover.is_entertainment,
            ..found
        }));
    }
    for entry in leftovers.entries {
        result.found.push(Found {
            reason: Some(format!(
                "{} was removed, and this still starts a program of it that is gone. A copy of \
                 the entry is kept in the run.",
                entry.left_by
            )),
            unlisted: entry.is_entertainment,
            autostart: Some(entry.copy.digest()),
            ..Found::without_model(target, entry.copy.label().into(), FolderSize::default())
        });
    }
    result
}

fn models(target: &'static Target, roots: &Roots) -> SearchResult {
    let report = list_running_models(roots);
    let found = report
        .models
        .into_iter()
        .map(|model| Found {
            target,
            size: FolderSize {
                bytes: model.bytes,
                newest: fs::metadata(&model.path)
                    .and_then(|meta| meta.modified())
                    .ok(),
                unreadable_dirs: 0,
            },
            path: model.path,
            model: Some(ModelUse {
                active: model.active,
                launchers: model.launchers,
            }),
            reason: None,
            unlisted: false,
            autostart: None,
        })
        .collect();
    SearchResult {
        finished: vec![target],
        found,
        skipped_dirs: report.skipped_dirs,
    }
}
