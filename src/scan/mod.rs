mod links;
mod walk;

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::SystemTime;

use crate::models::list_running_models;
use crate::roots::Roots;
use crate::target::{
    AI_MODELS, Item, ModelUse, Source, Target, approval, old_installers, source, targets,
};

pub(crate) use links::{is_link, is_link_entry};
pub(crate) use walk::is_skip_child_dir;
use walk::{FolderSize, NestedKind};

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
}

impl Found {
    fn without_model(target: &'static Target, path: PathBuf, size: FolderSize) -> Self {
        Self {
            target,
            path,
            size,
            model: None,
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
                    .filter(|found| found.target.id == finished.id)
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
    } = found;
    // A folder that could not be read may hold a newer file.
    let newest = size.newest.filter(|_| size.unreadable_dirs == 0);
    Item {
        target: target.id.to_owned(),
        path: path.clone(),
        bytes: size.bytes,
        newest,
        approval: approval(target, newest, now),
        model: model.clone(),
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
        })
        .collect();
    SearchResult {
        finished: vec![target],
        found,
        skipped_dirs: report.skipped_dirs,
    }
}
