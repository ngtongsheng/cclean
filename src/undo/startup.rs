//! The startup entries of a run that can be switched back now.

use super::{NotPutBack, note};
use crate::history::ChangedStartup;
use crate::roots::Roots;
use crate::startup::{entries_of, find_unchanged};
use crate::target::{Item, STARTUP_PC, startup_item};

/// One item for each entry that still is as cclean switched it. Why others stay goes to `left`.
pub(super) fn undo_items(
    changed: &[ChangedStartup],
    roots: &Roots,
    left: &mut Vec<NotPutBack>,
) -> Vec<Item> {
    let mut items = Vec::new();
    for of_pc in [false, true] {
        let mut changed = changed
            .iter()
            .filter(|done| (done.target == STARTUP_PC) == of_pc)
            .peekable();
        if changed.peek().is_none() {
            continue;
        }
        let entries = entries_of(roots, of_pc);
        for done in changed {
            match find_unchanged(&entries, &done.id, &done.digest, done.to) {
                Ok(entry) => items.push(startup_item(entry, done.from)),
                Err(why) => note(left, &done.target, format!("{}: {why}", done.name)),
            }
        }
    }
    items
}
