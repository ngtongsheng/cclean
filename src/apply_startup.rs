//! The startup entries of a plan. Each is looked up again by its id right before it is switched, and
//! its old state is saved in the run before that. An undo is the same with the states swapped.

use std::path::Path;

use crate::history::{ChangedStartup, ItemResult, Run, RunItem};
use crate::roots::Roots;
use crate::startup::{StartupEntry, StartupState, switch, unchanged_user_entry, user_entry};
use crate::state::StateError;
use crate::target::{Item, STARTUP};

/// Switches the entries of `items`. `save` gets the run with the old state of an entry before it is
/// written, and again after it. Returns whether something was changed.
pub(crate) fn apply_startup(
    roots: &Roots,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let mut changed_something = false;
    for planned in items {
        let (result, error) = match still_as_planned(roots, planned) {
            Err((result, why)) => (result, Some(why)),
            Ok((entry, to)) => {
                run.changed_startup.push(ChangedStartup {
                    target: planned.target.clone(),
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    digest: entry.digest.clone(),
                    from: entry.state,
                    to,
                });
                save(run)?;
                let written = switch(roots, &entry, to);
                let now = user_entry(roots, &entry.id).map(|entry| entry.state);
                // One that cannot be read any more may have been changed.
                let changed = now != Some(entry.state);
                changed_something |= changed;
                if !changed {
                    // A record of nothing would let an undo revert what someone else did.
                    run.changed_startup.pop();
                }
                match written {
                    Err(why) => (ItemResult::Failed, Some(why)),
                    Ok(()) if now == Some(to) => (ItemResult::Done, None),
                    Ok(()) => {
                        let why = format!("Windows does not show it as {} now.", to.word());
                        (ItemResult::Failed, Some(why))
                    }
                }
            }
        };
        run.items.push(RunItem {
            target: planned.target.clone(),
            path: planned.path.clone(),
            result,
            freed_bytes: 0,
            error,
        });
        save(run)?;
    }
    Ok(changed_something)
}

/// The entry and its new state, while it is as the plan found it. An error is why it stays.
fn still_as_planned(
    roots: &Roots,
    planned: &Item,
) -> Result<(StartupEntry, StartupState), (ItemResult, String)> {
    let failed = |why: &str| Err((ItemResult::Failed, why.to_owned()));
    if planned.target != STARTUP {
        return failed("cclean cannot switch the startup entries of the PC yet.");
    }
    let Some(startup) = planned.startup.as_ref().filter(|s| s.from != s.to) else {
        return failed("The plan does not say how to switch it.");
    };
    let entry = unchanged_user_entry(roots, &startup.id, &startup.digest, startup.from)
        .map_err(|why| (ItemResult::Skipped, why))?;
    // The question shows this name, and the plan file can be edited.
    if planned.path != Path::new(&entry.name) {
        return failed("The plan has another name for it.");
    }
    Ok((entry, startup.to))
}
