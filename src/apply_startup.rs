//! The startup entries of a plan. Each is looked up again by its id right before it is switched, and
//! its old state is saved in the run before that. An undo is the same with the states swapped. Those
//! of the PC are switched by the copy with admin rights; here is what comes before and after it.

use std::path::Path;

use crate::history::{ChangedStartup, ItemResult, Run, RunItem};
use crate::roots::Roots;
use crate::startup::{StartupEntry, StartupState, entries_of, find_unchanged, switch_and_look};
use crate::state::StateError;
use crate::target::{Item, STARTUP_PC};

/// Switches the entries of the user in `items`. `save` gets the run with the old state of an entry
/// before it is written, and again after it. Returns whether something was changed.
pub(crate) fn apply_startup(
    roots: &Roots,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let mut changed_something = false;
    for planned in items {
        let entries = entries_of(roots, false);
        let (result, error) = match still_as_planned(&entries, planned) {
            Err((result, why)) => (result, Some(why)),
            Ok((entry, to)) => {
                run.changed_startup.push(record(planned, entry, to));
                save(run)?;
                let switched = switch_and_look(roots, entry, to);
                changed_something |= switched.changed;
                if !switched.changed {
                    // A record of nothing would let an undo revert what someone else did.
                    run.changed_startup.pop();
                }
                match switched.outcome {
                    Ok(()) => (ItemResult::Done, None),
                    Err(why) => (ItemResult::Failed, Some(why)),
                }
            }
        };
        run.items.push(run_item(planned, result, error));
        save(run)?;
    }
    Ok(changed_something)
}

/// Gets the entries of the PC in `items` ready for the copy with admin rights, and returns the items
/// that it has to do; items of other targets are returned as they are. The old states are saved in
/// the run here, because the copy writes to no folder of the user. An entry that is not as planned
/// gets its item in the run and is left out.
pub(crate) fn prepare_startup_of_pc(
    roots: &Roots,
    items: Vec<Item>,
    run: &mut Run,
    save: impl FnOnce(&Run) -> Result<(), StateError>,
) -> Result<Vec<Item>, StateError> {
    if !items.iter().any(is_of_pc) {
        return Ok(items);
    }
    let entries = entries_of(roots, true);
    let mut ready = Vec::new();
    for planned in items {
        if is_of_pc(&planned) {
            match still_as_planned(&entries, &planned) {
                Ok((entry, to)) => run.changed_startup.push(record(&planned, entry, to)),
                Err((result, why)) => {
                    run.items.push(run_item(&planned, result, Some(why)));
                    continue;
                }
            }
        }
        ready.push(planned);
    }
    save(run)?;
    Ok(ready)
}

/// Drops the records of the entries of the PC that are as they were. The copy with admin rights has
/// ended by now. Returns whether it changed one, whatever it said about it.
pub(crate) fn drop_unchanged_startup(roots: &Roots, run: &mut Run) -> bool {
    let is_of_pc = |changed: &ChangedStartup| changed.target == STARTUP_PC;
    if !run.changed_startup.iter().any(is_of_pc) {
        return false;
    }
    let entries = entries_of(roots, true);
    // One that cannot be read any more may have been changed.
    let is_unchanged = |changed: &ChangedStartup| {
        let now = entries.iter().find(|entry| entry.id == changed.id);
        now.is_some_and(|entry| entry.state == changed.from)
    };
    run.changed_startup
        .retain(|changed| !is_of_pc(changed) || !is_unchanged(changed));
    run.changed_startup.iter().any(is_of_pc)
}

fn is_of_pc(item: &Item) -> bool {
    item.target == STARTUP_PC
}

fn record(planned: &Item, entry: &StartupEntry, to: StartupState) -> ChangedStartup {
    ChangedStartup {
        target: planned.target.clone(),
        id: entry.id.clone(),
        name: entry.name.clone(),
        digest: entry.digest.clone(),
        from: entry.state,
        to,
    }
}

fn run_item(planned: &Item, result: ItemResult, error: Option<String>) -> RunItem {
    RunItem {
        target: planned.target.clone(),
        path: planned.path.clone(),
        result,
        freed_bytes: 0,
        freed_memory_bytes: None,
        recycled_bytes: None,
        error,
    }
}

/// The entry of `entries` and its new state, while it is as the plan found it. An error is why it
/// stays.
fn still_as_planned<'a>(
    entries: &'a [StartupEntry],
    planned: &Item,
) -> Result<(&'a StartupEntry, StartupState), (ItemResult, String)> {
    let failed = |why: &str| Err((ItemResult::Failed, why.to_owned()));
    let Some(startup) = planned.startup.as_ref().filter(|s| s.from != s.to) else {
        return failed("The plan does not say how to switch it.");
    };
    let entry = find_unchanged(entries, &startup.id, &startup.digest, startup.from)
        .map_err(|why| (ItemResult::Skipped, why))?;
    // The question shows this name, and the plan file can be edited.
    if planned.path != Path::new(&entry.name) {
        return failed("The plan has another name for it.");
    }
    Ok((entry, startup.to))
}
