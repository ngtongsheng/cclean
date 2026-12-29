//! What `optimise` does: it empties caches that Windows fills again by itself.

pub(crate) mod dns;
pub(crate) mod icon_cache;

use std::path::PathBuf;

use crate::approve::Place;
use crate::roots::Roots;
use crate::target::{FLUSH_DNS, ICON_CACHE, Item, optimise_item, targets};

/// The items of `ids`, which are optimise items. With a moved state folder there are none.
pub fn optimise_items(roots: &Roots, place: &Place, ids: &[&str]) -> Vec<Item> {
    if *place == Place::MovedState {
        return Vec::new();
    }
    ids.iter()
        .filter_map(|id| targets().find(|target| target.id == *id))
        .filter_map(|target| match target.id {
            FLUSH_DNS => Some(optimise_item(target, PathBuf::from(FLUSH_DNS), 0)),
            ICON_CACHE => {
                let folder = icon_cache::folder(roots);
                // A cache that cannot be read is told when it is to be deleted.
                let files = icon_cache::files(roots).unwrap_or_default();
                let bytes = files.iter().map(|file| file.bytes).sum();
                Some(optimise_item(target, folder, bytes))
            }
            _ => None,
        })
        .collect()
}
