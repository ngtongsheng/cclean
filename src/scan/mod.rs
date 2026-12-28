mod links;
mod walk;

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::roots::Roots;
use crate::target::{Item, Source, Target, approval, source, targets};

pub(crate) use links::{is_link, is_link_entry};
pub(crate) use walk::is_skip_child_dir;
use walk::{FolderSize, NestedName};

/// The grouping that the `scan` and `clean` commands print. It goes away with `scan`; the
/// approval of an item replaces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Safe,
    Ask,
    Dev,
}

impl Kind {
    pub fn of(target: &Target) -> Self {
        match target.id {
            "temp" | "crashdumps" | "dxcache" | "npm-cache" | "agent-browser" => Self::Safe,
            "cargo-target" | "node-modules" | "pnpm-store" => Self::Dev,
            _ => Self::Ask,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategorySize {
    pub id: &'static str,
    pub title: &'static str,
    pub kind: Kind,
    pub bytes: u64,
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScanReport {
    pub total_bytes: u64,
    pub skipped_dirs: u64,
    pub categories: Vec<CategorySize>,
}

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
    /// All nested targets together, so that the project folders are read once.
    Nested {
        roots: Vec<PathBuf>,
        names: Vec<NestedName>,
    },
}

struct SearchResult {
    finished: Vec<&'static Target>,
    found: Vec<(&'static Target, PathBuf, FolderSize)>,
    skipped_dirs: u64,
}

pub fn scan(roots: &Roots) -> ScanReport {
    let ids: Vec<&str> = targets().map(|target| target.id).collect();
    scan_selected(roots, &ids)
}

pub fn scan_selected(roots: &Roots, ids: &[&str]) -> ScanReport {
    let findings = find_items(roots, ids, SystemTime::now(), |_| {});
    let categories: Vec<CategorySize> = targets()
        .filter(|target| ids.contains(&target.id))
        .map(|target| {
            let items = || {
                findings
                    .items
                    .iter()
                    .filter(|item| item.target == target.id)
            };
            CategorySize {
                id: target.id,
                title: target.title,
                kind: Kind::of(target),
                bytes: items().map(|item| item.bytes).sum(),
                paths: items().map(|item| item.path.clone()).collect(),
            }
        })
        .collect();
    ScanReport {
        total_bytes: categories.iter().map(|category| category.bytes).sum(),
        skipped_dirs: findings.skipped_dirs,
        categories,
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
        for search in searches(roots, ids) {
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
                    .filter(|(target, ..)| target.id == finished.id)
                    .map(|(.., size)| size.bytes)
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
                .filter(|(owner, ..)| owner.id == target.id)
                .map(|(_, path, size)| item(target, path.clone(), size, now)),
        );
        items[start..].sort_by(|a: &Item, b: &Item| a.path.cmp(&b.path));
    }
    Findings {
        items,
        skipped_dirs,
    }
}

fn item(target: &Target, path: PathBuf, size: &FolderSize, now: SystemTime) -> Item {
    // A folder that could not be read may hold a newer file.
    let newest = size.newest.filter(|_| size.unreadable_dirs == 0);
    Item {
        target: target.id.to_owned(),
        path,
        bytes: size.bytes,
        newest,
        approval: approval(target, newest, now),
    }
}

fn searches(roots: &Roots, ids: &[&str]) -> Vec<Search> {
    let mut searches = Vec::new();
    let mut nested_roots = Vec::new();
    let mut names = Vec::new();
    for target in targets() {
        let chosen = ids.contains(&target.id);
        match source(target, roots) {
            Some(Source::Root {
                path,
                skip_child_dirs,
            }) if chosen => searches.push(Search::Folder {
                target,
                path,
                skip_child_dirs,
            }),
            Some(Source::Nested { roots, dir_name }) => {
                if chosen {
                    nested_roots.extend(roots);
                }
                names.push(NestedName {
                    target,
                    dir_name,
                    chosen,
                });
            }
            _ => {}
        }
    }
    nested_roots.sort();
    nested_roots.dedup();
    if !nested_roots.is_empty() {
        searches.push(Search::Nested {
            roots: nested_roots,
            names,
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
                let size = match fs::symlink_metadata(&path) {
                    Ok(meta) if is_link(&meta) || !meta.is_dir() => Some(FolderSize::default()),
                    Ok(_) => Some(walk::measure(&path, skip_child_dirs)),
                    Err(err) if err.kind() == ErrorKind::NotFound => None,
                    Err(_) => {
                        return SearchResult {
                            finished: vec![target],
                            found: Vec::new(),
                            skipped_dirs: 1,
                        };
                    }
                };
                SearchResult {
                    finished: vec![target],
                    skipped_dirs: size.as_ref().map_or(0, |size| size.unreadable_dirs),
                    found: size.map(|size| (target, path, size)).into_iter().collect(),
                }
            }
            Self::Nested { roots, names } => {
                let (folders, unreadable_dirs) = walk::find_nested(&roots, &names);
                let inside: u64 = folders
                    .iter()
                    .map(|folder| folder.size.unreadable_dirs)
                    .sum();
                SearchResult {
                    finished: names
                        .iter()
                        .filter(|name| name.chosen)
                        .map(|name| name.target)
                        .collect(),
                    found: folders
                        .into_iter()
                        .map(|folder| (folder.target, folder.path, folder.size))
                        .collect(),
                    skipped_dirs: unreadable_dirs + inside,
                }
            }
        }
    }
}
