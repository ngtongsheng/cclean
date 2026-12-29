//! The startup entries of a run that can be switched back now.

use super::{NotPutBack, note};
use crate::history::ChangedStartup;
use crate::roots::Roots;
use crate::startup::unchanged_user_entry;
use crate::target::{Item, startup_item};

/// One item for each entry that still is as cclean switched it. Why others stay goes to `left`.
pub(super) fn undo_items(
    changed: &[ChangedStartup],
    roots: &Roots,
    left: &mut Vec<NotPutBack>,
) -> Vec<Item> {
    let mut items = Vec::new();
    for done in changed {
        match unchanged_user_entry(roots, &done.id, &done.digest, done.to) {
            Ok(entry) => items.push(startup_item(&entry, done.from)),
            Err(why) => note(left, &done.target, format!("{}: {why}", done.name)),
        }
    }
    items
}
