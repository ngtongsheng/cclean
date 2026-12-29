//! The optimise items of a plan. What each does is compiled in: the path in the plan is not used
//! to delete anything.

use crate::approve::Place;
use crate::clean::ProtectedPaths;
use crate::history::{ItemResult, Run, RunItem};
use crate::optimise::{dns, icon_cache};
use crate::roots::Roots;
use crate::state::StateError;
use crate::target::{FLUSH_DNS, ICON_CACHE, Item};

/// Does the items. `save` gets the run after each one. Returns whether something was changed.
pub(crate) fn apply_optimise(
    roots: &Roots,
    place: &Place,
    protected: &ProtectedPaths,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let mut changed_something = false;
    for planned in items {
        match planned.target.as_str() {
            FLUSH_DNS => {
                let (result, error) = match dns::flush(place) {
                    Ok(()) => (ItemResult::Done, None),
                    Err(why) => (ItemResult::Failed, Some(why)),
                };
                changed_something |= result == ItemResult::Done;
                run.items.push(run_item(planned, result, 0, error));
            }
            ICON_CACHE => {
                changed_something |= empty_icon_cache(roots, place, protected, planned, run)
            }
            _ => {}
        }
        save(run)?;
    }
    Ok(changed_something)
}

fn empty_icon_cache(
    roots: &Roots,
    place: &Place,
    protected: &ProtectedPaths,
    planned: &Item,
    run: &mut Run,
) -> bool {
    let emptied = if *place == Place::MovedState {
        Err("CCLEAN_HOME is set, so nothing is deleted here.".to_owned())
    } else {
        icon_cache::empty(roots, protected)
            .map_err(|err| format!("The icon cache could not be read: {err}"))
    };
    let emptied = match emptied {
        Ok(emptied) => emptied,
        Err(why) => {
            run.items
                .push(run_item(planned, ItemResult::Failed, 0, Some(why)));
            return false;
        }
    };
    let nothing_went = !emptied.deleted_something && !emptied.left.is_empty();
    let (result, error) = if nothing_went {
        let why = "Nothing in it could be deleted.".to_owned();
        (ItemResult::Skipped, Some(why))
    } else {
        (ItemResult::Done, None)
    };
    run.freed_bytes += emptied.freed_bytes;
    run.items
        .push(run_item(planned, result, emptied.freed_bytes, error));
    for (path, why) in emptied.left {
        let file = Item {
            path,
            ..planned.clone()
        };
        run.items
            .push(run_item(&file, ItemResult::Skipped, 0, Some(why)));
    }
    emptied.deleted_something
}

fn run_item(
    planned: &Item,
    result: ItemResult,
    freed_bytes: u64,
    error: Option<String>,
) -> RunItem {
    RunItem {
        target: planned.target.clone(),
        path: planned.path.clone(),
        result,
        freed_bytes,
        freed_memory_bytes: None,
        recycled_bytes: None,
        error,
    }
}
