//! The autostart entries of a plan. Each is read again right before it goes, and its old state
//! is saved in the run before that.

use crate::apps::{leftovers, read_autostart, remove_autostart};
use crate::history::{ItemResult, Run, RunItem};
use crate::roots::Roots;
use crate::state::StateError;
use crate::target::Item;

/// Removes the entries of `items`. `save` gets the run with the copy of an entry before that
/// entry is removed, and again after it. Returns whether something was removed.
pub(crate) fn apply_autostart(
    roots: &Roots,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let mut removed_something = false;
    for planned in items {
        let current = leftovers(roots)
            .entries
            .into_iter()
            .find(|entry| planned.path.to_str() == Some(entry.copy.label().as_str()));
        let (result, error) = match current {
            None => (
                ItemResult::Skipped,
                Some(
                    "It is gone, or it no longer starts a missing program of a removed app."
                        .to_owned(),
                ),
            ),
            Some(entry) if planned.autostart != Some(entry.copy.digest()) => (
                ItemResult::Skipped,
                Some("It changed after the plan was made.".to_owned()),
            ),
            Some(entry) => {
                run.removed_autostart.push(entry.copy.clone());
                save(run)?;
                match remove_autostart(roots, &entry.copy) {
                    Err(why) => (ItemResult::Failed, Some(why)),
                    Ok(()) if is_there(roots, &entry.copy.label()) => (
                        ItemResult::Failed,
                        Some("It is still there after it was deleted.".to_owned()),
                    ),
                    Ok(()) => (ItemResult::Done, None),
                }
            }
        };
        removed_something |= result == ItemResult::Done;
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
    Ok(removed_something)
}

fn is_there(roots: &Roots, label: &str) -> bool {
    let entries = read_autostart(roots).entries;
    entries.iter().any(|entry| entry.copy.label() == label)
}
