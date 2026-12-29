//! The Windows settings of a plan. Each is read again right before it goes off, and its old values
//! are saved in the run before that. A plan only names a setting: keys and values are compiled in.

use std::path::PathBuf;

use crate::debloat::{
    Setting, SettingChange, SettingsRegistry, changes, check_restorable, setting, turn_off,
};
use crate::history::{ChangedSetting, ItemResult, Run, RunItem};
use crate::state::StateError;
use crate::target::Item;

/// Turns the user settings of `items` off. `save` gets the run with the old values of a setting before
/// the first of them is written, and again after the last. Returns whether something was changed.
pub(crate) fn apply_debloat(
    registry: &SettingsRegistry,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let mut changed_something = false;
    for planned in items {
        let Some(setting) = setting(&planned.target) else {
            continue;
        };
        let (result, error) = match still_as_planned(setting, registry, planned) {
            Err((result, why)) => (result, Some(why)),
            Ok(values) => {
                run.changed_settings.push(ChangedSetting {
                    target: setting.id.to_owned(),
                    values: values.clone(),
                });
                save(run)?;
                let outcome = turn_off(setting, registry, &values);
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
    let mut ready = Vec::new();
    for planned in items {
        let Some(setting) = setting(&planned.target) else {
            ready.push(planned);
            continue;
        };
        let values = still_as_planned(setting, registry, &planned).and_then(|values| {
            // The copy looks at this too. Here it saves a prompt that leads to nothing.
            check_restorable(setting, &values).map_err(|why| (ItemResult::Failed, why))?;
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

/// A write that failed can have done a part. Unreadable counts as changed.
fn is_changed(setting: &Setting, registry: &SettingsRegistry, before: &[SettingChange]) -> bool {
    changes(setting, registry).ok().as_deref() != Some(before)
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
    setting: &Setting,
    registry: &SettingsRegistry,
    planned: &Item,
) -> Result<Vec<SettingChange>, (ItemResult, String)> {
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
