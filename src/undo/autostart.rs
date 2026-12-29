//! The autostart entries of a run that can be put back, and putting them back. Each comes from the
//! copy that the run saved before it removed the entry.

use std::path::PathBuf;

use super::{NotPutBack, note};
use crate::apps::{AutostartCopy, Spot, look_at_autostart, restore_autostart};
use crate::history::{ItemResult, Run, RunItem};
use crate::roots::Roots;
use crate::state::StateError;
use crate::target::{Approval, Item, LEFTOVERS};

const COMES_BACK: &str = "It puts an autostart entry back. The program that it starts may be gone.";
const TAKEN: &str = "Something with this name is there now, so it stays as it is.";

/// One item for each entry of `removed` whose name is free. Why others stay goes to `left`; one
/// that is there as it was is not worth a word.
pub(super) fn undo_items(
    removed: &[AutostartCopy],
    roots: &Roots,
    left: &mut Vec<NotPutBack>,
) -> Vec<Item> {
    let mut items: Vec<Item> = Vec::new();
    for copy in removed {
        let label = copy.label();
        match look_at_autostart(roots, copy) {
            Ok(Spot::Free) => {
                if !items.iter().any(|item| item.path.to_str() == Some(&label)) {
                    items.push(item(label, copy.digest()));
                }
            }
            Ok(Spot::Same) => {}
            Ok(Spot::Taken) => note(left, LEFTOVERS, format!("{label}: {TAKEN}")),
            Err(why) => note(left, LEFTOVERS, format!("{label}: {why}")),
        }
    }
    items
}

fn item(label: String, digest: String) -> Item {
    Item {
        target: LEFTOVERS.to_owned(),
        path: PathBuf::from(label),
        bytes: 0,
        newest: None,
        unlisted: false,
        approval: Approval::Ask {
            reason: COMES_BACK.to_owned(),
        },
        model: None,
        app: None,
        autostart: Some(digest),
        change: Vec::new(),
        package: None,
        startup: None,
    }
}

/// Puts the entries of `items` back from the copies in `undone`. Returns whether one is back.
pub(crate) fn restore_entries(
    roots: &Roots,
    undone: &Run,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let mut restored_something = false;
    for planned in items {
        let copy = undone.removed_autostart.iter().find(|copy| {
            planned.path.to_str() == Some(copy.label().as_str())
                && planned.autostart == Some(copy.digest())
        });
        let (result, error) = match copy {
            None => (
                ItemResult::Failed,
                Some("The run that it undoes has no such entry any more.".to_owned()),
            ),
            Some(copy) => restore_one(roots, copy),
        };
        restored_something |= result == ItemResult::Done;
        run.items.push(RunItem {
            target: planned.target.clone(),
            path: planned.path.clone(),
            result,
            freed_bytes: 0,
            freed_memory_bytes: None,
            recycled_bytes: None,
            error,
        });
        save(run)?;
    }
    Ok(restored_something)
}

fn restore_one(roots: &Roots, copy: &AutostartCopy) -> (ItemResult, Option<String>) {
    let failed = |why: String| (ItemResult::Failed, Some(why));
    match look_at_autostart(roots, copy) {
        Err(why) => failed(why),
        Ok(Spot::Same | Spot::Taken) => (ItemResult::Skipped, Some(TAKEN.to_owned())),
        Ok(Spot::Free) => match restore_autostart(roots, copy) {
            Err(why) => failed(why),
            Ok(()) if matches!(look_at_autostart(roots, copy), Ok(Spot::Free) | Err(_)) => {
                failed("It is not there after it was put back.".to_owned())
            }
            Ok(()) => (ItemResult::Done, None),
        },
    }
}
