mod delete;
mod inspect;
mod protect;

use std::fmt;
use std::path::PathBuf;

use serde::Serialize;

use crate::roots::Roots;
use crate::scan::{self, CategorySize, Kind};
use crate::target::targets;

pub(crate) use delete::{Deletion, Left, LeftReason, delete_target};
pub(crate) use inspect::inspect_unused;
pub use protect::ProtectedPaths;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CleanReport {
    pub applied: bool,
    pub total_bytes: u64,
    pub freed_bytes: u64,
    pub failed: Vec<CleanFailure>,
    pub categories: Vec<CategoryClean>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CategoryClean {
    pub id: &'static str,
    pub title: &'static str,
    pub kind: Kind,
    pub bytes: u64,
    pub freed_bytes: u64,
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CleanFailure {
    pub path: PathBuf,
    pub error: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownCategory(pub String);

impl fmt::Display for UnknownCategory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "unknown category: {}", self.0)
    }
}

impl std::error::Error for UnknownCategory {}

impl CategoryClean {
    fn from_size(size: &CategorySize) -> Self {
        Self {
            id: size.id,
            title: size.title,
            kind: size.kind,
            bytes: size.bytes,
            freed_bytes: 0,
            paths: size.paths.clone(),
        }
    }
}

pub fn clean(
    roots: &Roots,
    protected: &ProtectedPaths,
    ids: &[&str],
    apply: bool,
) -> Result<CleanReport, UnknownCategory> {
    for &id in ids {
        if !targets().any(|target| target.id == id) {
            return Err(UnknownCategory(id.to_owned()));
        }
    }

    let before = scan::scan_selected(roots, ids);
    let selected = |size: &&CategorySize| ids.contains(&size.id);
    let mut categories: Vec<CategoryClean> = before
        .categories
        .iter()
        .filter(selected)
        .map(CategoryClean::from_size)
        .collect();
    let total_bytes = categories.iter().map(|category| category.bytes).sum();

    let mut failures = Vec::new();
    if apply {
        for size in before.categories.iter().filter(selected) {
            let target = targets()
                .find(|target| target.id == size.id)
                .expect("scanned category is a target");
            let mut deletion = Deletion::new(protected);
            delete_target(target, roots, &size.paths, &mut deletion);
            failures.extend(deletion.left.into_iter().map(|left| CleanFailure {
                path: left.path,
                error: left.message,
            }));
        }

        let after = scan::scan_selected(roots, ids);
        let mut freed_bytes = 0;
        for category in &mut categories {
            let remaining = after
                .categories
                .iter()
                .find(|size| size.id == category.id)
                .map_or(0, |size| size.bytes);
            category.freed_bytes = category.bytes.saturating_sub(remaining);
            freed_bytes += category.freed_bytes;
        }
        return Ok(CleanReport {
            applied: true,
            total_bytes,
            freed_bytes,
            failed: failures,
            categories,
        });
    }

    Ok(CleanReport {
        applied: false,
        total_bytes,
        freed_bytes: 0,
        failed: failures,
        categories,
    })
}
