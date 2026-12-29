//! What `optimise` does: it empties caches that Windows fills again by itself. Its repairs need
//! admin rights, so their jobs are in `elevate`.

pub(crate) mod dns;
pub(crate) mod icon_cache;

use std::path::PathBuf;

use crate::approve::Place;
use crate::roots::Roots;
use crate::target::{
    COMPONENT_CLEANUP, FLUSH_DNS, ICON_CACHE, Item, SYSTEM_FILES, TRIM, optimise_item, targets,
};

/// The items of `ids`, which are optimise items, in the order in which they are done. With a
/// moved state folder there are none.
pub fn optimise_items(roots: &Roots, place: &Place, ids: &[&str]) -> Vec<Item> {
    if *place == Place::MovedState {
        return Vec::new();
    }
    targets()
        .filter(|target| ids.contains(&target.id))
        .filter_map(|target| {
            let (path, bytes) = about(roots, target.id)?;
            Some(optimise_item(target, path, bytes))
        })
        .collect()
}

/// What an item is about, and how much it takes. A repair takes no path from here.
fn about(roots: &Roots, id: &str) -> Option<(PathBuf, u64)> {
    let windows = || roots.windows.clone().unwrap_or_default();
    match id {
        FLUSH_DNS => Some((PathBuf::from(FLUSH_DNS), 0)),
        ICON_CACHE => {
            let folder = icon_cache::folder(roots);
            // A cache that cannot be read is told when it is to be deleted.
            let files = icon_cache::files(roots).unwrap_or_default();
            let bytes = files.iter().map(|file| file.bytes).sum();
            Some((folder, bytes))
        }
        COMPONENT_CLEANUP => Some((windows().join("WinSxS"), 0)),
        SYSTEM_FILES => Some((windows(), 0)),
        // The drive of the Windows folder.
        TRIM => Some((windows().components().take(2).collect(), 0)),
        _ => None,
    }
}
