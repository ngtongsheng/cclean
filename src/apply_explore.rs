//! The files and folders that a plan moves to the Recycle Bin. Each is looked at again: only what may
//! still go, did not change and is not in use is moved, as a whole or not at all.

use std::time::SystemTime;

use crate::apply::Workplace;
use crate::clean::{LeftReason, inspect_unused, program_using, running_programs};
use crate::explore::Refusals;
use crate::history::{ItemResult, Run, RunItem};
use crate::recycle_bin::{PutIn, put_in};
use crate::state::StateError;
use crate::target::Item;

/// Moves the items of a plan that was made at `made`. `save` gets the run after each one. Returns
/// whether something is no longer where it was.
pub(crate) fn apply_explore(
    workplace: Workplace<'_>,
    items: &[Item],
    made: SystemTime,
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let refusals = Refusals::read(workplace.roots, workplace.protected, workplace.program);
    let mut moved_something = false;
    for planned in items {
        let moved = match ready(workplace, &refusals, planned, made) {
            Ok(bytes) => (bytes, put_in(&workplace.roots.recycle_bin, &planned.path)),
            Err((result, why)) => {
                run.items.push(run_item(planned, result, None, Some(why)));
                save(run)?;
                continue;
            }
        };
        moved_something |= !matches!(moved, (_, PutIn::StillThere(_)));
        run.items.push(match moved {
            (bytes, PutIn::Moved) => run_item(planned, ItemResult::Done, Some(bytes), None),
            (_, PutIn::StillThere(why) | PutIn::Lost(why)) => {
                run_item(planned, ItemResult::Failed, None, Some(why))
            }
        });
        save(run)?;
    }
    Ok(moved_something)
}

/// The size of what may be moved now, or why it stays.
fn ready(
    workplace: Workplace<'_>,
    refusals: &Refusals<'_>,
    planned: &Item,
    made: SystemTime,
) -> Result<u64, (ItemResult, String)> {
    let failed = |why| (ItemResult::Failed, why);
    let path = &planned.path;
    let bytes = refusals.check(path).map_err(failed)?;
    inspect_unused(path, made, workplace.protected).map_err(|left| {
        let result = match left.reason {
            LeftReason::Changed => ItemResult::Skipped,
            _ => ItemResult::Failed,
        };
        (result, format!("{}: {}", left.path.display(), left.message))
    })?;
    if bytes != planned.bytes {
        let why = "Its size is not the one in the plan.";
        return Err((ItemResult::Skipped, why.to_owned()));
    }
    let running = running_programs(workplace.place).map_err(|err| failed(err.to_string()))?;
    if let Some(program) = program_using(&running, &[], path) {
        let why = format!("A program runs from it: {}.", program.display());
        return Err((ItemResult::Skipped, why));
    }
    Ok(bytes)
}

fn run_item(
    planned: &Item,
    result: ItemResult,
    recycled_bytes: Option<u64>,
    error: Option<String>,
) -> RunItem {
    RunItem {
        target: planned.target.clone(),
        path: planned.path.clone(),
        result,
        freed_bytes: 0,
        freed_memory_bytes: None,
        recycled_bytes,
        error,
    }
}
