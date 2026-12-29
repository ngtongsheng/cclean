//! The Windows settings of a plan. Each is read again right before it goes off, and its old values
//! are saved in the run before that. A plan only names a setting: keys and values are compiled in.

use std::path::PathBuf;

use crate::debloat::{Setting, SettingChange, SettingsRegistry, changes, setting, turn_off};
use crate::history::{ChangedSetting, ItemResult, Run, RunItem};
use crate::state::StateError;
use crate::target::Item;

/// Turns the settings of `items` off. `save` gets the run with the old values of a setting before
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
                // One that failed can have written a part. Unreadable counts as changed.
                changed_something |= changes(setting, registry).ok().as_ref() != Some(&values);
                match outcome {
                    Ok(()) => (ItemResult::Done, None),
                    Err(why) => (ItemResult::Failed, Some(why)),
                }
            }
        };
        run.items.push(RunItem {
            target: setting.id.to_owned(),
            path: PathBuf::from(setting.title),
            result,
            freed_bytes: 0,
            error,
        });
        save(run)?;
    }
    Ok(changed_something)
}

/// What is to be written, when that is what the plan says too. An error is why nothing is written.
fn still_as_planned(
    setting: &Setting,
    registry: &SettingsRegistry,
    planned: &Item,
) -> Result<Vec<SettingChange>, (ItemResult, String)> {
    if setting.admin {
        let why = "It needs admin rights, and cclean cannot turn such a setting off yet.";
        return Err((ItemResult::Failed, why.to_owned()));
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
