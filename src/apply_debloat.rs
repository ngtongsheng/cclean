//! The Windows settings of a plan. Each is read again right before it is changed, and its values are
//! saved in the run before that. A plan only names a setting: keys and values are compiled in, and
//! only an undo takes the old values from it. Which of the two it is, is in the run.

use std::path::PathBuf;

use crate::debloat::{
    Kept, Setting, SettingChange, SettingsRegistry, changes, check_put_back, check_restorable,
    is_changed, put_back, setting, turn_off,
};
use crate::history::{ChangedSetting, ItemResult, Run, RunItem};
use crate::state::StateError;
use crate::target::Item;

/// Turns the user settings of `items` off, or puts them back. `save` gets the run with the old values
/// of a setting before the first of them is written, and again after the last. Returns whether
/// something was changed.
pub(crate) fn apply_debloat(
    registry: &SettingsRegistry,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let undo = run.undo_of.is_some();
    let mut changed_something = false;
    for planned in items {
        let Some(setting) = setting(&planned.target) else {
            continue;
        };
        let (result, error) = match still_as_planned(setting, registry, planned, undo) {
            Err((result, why)) => (result, Some(why)),
            Ok(values) => {
                run.changed_settings.push(ChangedSetting {
                    target: setting.id.to_owned(),
                    values: values.clone(),
                });
                save(run)?;
                let outcome = if undo {
                    put_back(setting, registry, &values)
                } else {
                    turn_off(setting, registry, &values)
                };
                changed_something |= is_changed(setting, registry, &values);
                match outcome {
                    Ok(()) => (ItemResult::Done, None),
                    Err(why) => (ItemResult::Failed, Some(why)),
                }
            }
        };
        run.items.push(entry(setting, result, error));
        save(run)?;
    }
    Ok(changed_something)
}

/// Gets the admin items ready for the copy with admin rights, and returns those that it has to do.
/// The old values of a setting are saved in the run here, because the copy writes to no folder of
/// the user. A setting that is not as planned gets its entry in the run and is left out.
pub(crate) fn prepare_admin_items(
    registry: &SettingsRegistry,
    items: Vec<Item>,
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<Vec<Item>, StateError> {
    let undo = run.undo_of.is_some();
    let mut ready = Vec::new();
    for planned in items {
        let Some(setting) = setting(&planned.target) else {
            ready.push(planned);
            continue;
        };
        let values = still_as_planned(setting, registry, &planned, undo).and_then(|values| {
            // The copy looks at this too. Here it saves a prompt that leads to nothing.
            if !undo {
                check_restorable(setting, &values).map_err(|why| (ItemResult::Failed, why))?;
            }
            Ok(values)
        });
        match values {
            Ok(values) => {
                run.changed_settings.push(ChangedSetting {
                    target: setting.id.to_owned(),
                    values,
                });
                ready.push(Item {
                    path: PathBuf::from(setting.title),
                    ..planned
                });
            }
            Err((result, why)) => run.items.push(entry(setting, result, Some(why))),
        }
        save(run)?;
    }
    Ok(ready)
}

/// Whether the copy with admin rights changed one of the settings that `prepare_admin_items`
/// returned, whatever it said about them.
pub(crate) fn changed_by_copy(registry: &SettingsRegistry, items: &[Item]) -> bool {
    items.iter().any(|item| {
        setting(&item.target).is_some_and(|setting| is_changed(setting, registry, &item.change))
    })
}

fn entry(setting: &Setting, result: ItemResult, error: Option<String>) -> RunItem {
    RunItem {
        target: setting.id.to_owned(),
        path: PathBuf::from(setting.title),
        result,
        freed_bytes: 0,
        error,
    }
}

/// What is to be written, when that is what the plan says too. An error is why nothing is written.
fn still_as_planned(
    setting: &'static Setting,
    registry: &SettingsRegistry,
    planned: &Item,
    undo: bool,
) -> Result<Vec<SettingChange>, (ItemResult, String)> {
    if undo {
        return still_to_put_back(setting, registry, planned);
    }
    let current = changes(setting, registry)
        .map_err(|err| (ItemResult::Failed, format!("It could not be read: {err}")))?;
    let why = if current.is_empty() {
        "It is off already."
    } else if current != planned.change {
        "It changed after the plan was made."
    } else {
        return Ok(current);
    };
    Err((ItemResult::Skipped, why.to_owned()))
}

/// The same for an undo: one value that cannot go back keeps the whole setting as it is.
fn still_to_put_back(
    setting: &'static Setting,
    registry: &SettingsRegistry,
    planned: &Item,
) -> Result<Vec<SettingChange>, (ItemResult, String)> {
    for change in &planned.change {
        check_put_back(setting, registry, change).map_err(|kept| {
            let result = match kept {
                Kept::IsBack | Kept::Changed => ItemResult::Skipped,
                Kept::Unknown | Kept::NotAllowed | Kept::Unreadable(_) => ItemResult::Failed,
            };
            (result, kept.to_string())
        })?;
    }
    if planned.change.is_empty() {
        return Err((
            ItemResult::Failed,
            "The plan names no value of it.".to_owned(),
        ));
    }
    Ok(planned.change.clone())
}
