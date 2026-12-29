//! The Windows settings and Store apps of a plan. Each is read again right before it is changed, and
//! what it was is saved in the run before that. A plan only names a setting: keys and values are
//! compiled in, and only an undo takes the old values from it. Which of the two it is, is in the run.
//! The family of a Store app is compiled in too.

use std::path::PathBuf;

use crate::debloat::{
    Kept, Package, Packages, Setting, SettingChange, SettingsRegistry, StoreApp, changes,
    check_restorable, is_changed, package_of, put_back, setting, still_to_write, store_app,
    turn_off,
};
use crate::history::{ChangedSetting, ItemResult, RemovedStoreApp, Run, RunItem};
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
                let changed = is_changed(setting, registry, &values);
                changed_something |= changed;
                // A record of nothing would let an undo revert what someone else did.
                if outcome.is_err() && !changed {
                    run.changed_settings.pop();
                }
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

/// Removes the Store apps of `items` one after the other. `save` gets the run with an app before its
/// removal, and again after it. Returns whether one is gone.
pub(crate) fn remove_store_apps(
    packages: &Packages,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let mut removed_something = false;
    for planned in items {
        let Some(app) = store_app(&planned.target) else {
            continue;
        };
        let (result, error) = match still_installed(app, packages, planned) {
            Err((result, why)) => (result, Some(why)),
            Ok(package) => {
                run.removed_store_apps.push(RemovedStoreApp {
                    target: app.id.to_owned(),
                    family: package.family.clone(),
                    package: package.full_name.clone(),
                });
                save(run)?;
                match packages.remove(&package) {
                    Ok(()) => {
                        removed_something = true;
                        (ItemResult::Done, None)
                    }
                    Err(why) => (ItemResult::Failed, Some(why)),
                }
            }
        };
        run.items.push(RunItem {
            target: app.id.to_owned(),
            path: PathBuf::from(app.title),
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

/// The package of `app` when it is the one that the plan names. An error is why it stays.
fn still_installed(
    app: &StoreApp,
    packages: &Packages,
    planned: &Item,
) -> Result<Package, (ItemResult, String)> {
    let installed = packages.list().map_err(|err| {
        let why = format!("The Store apps could not be read: {err}");
        (ItemResult::Failed, why)
    })?;
    let why = match package_of(app, &installed) {
        None => "It is not installed any more.",
        Some(package) if Some(&package.full_name) != planned.package.as_ref() => {
            "It changed after the plan was made."
        }
        Some(package) if !package.removable => "Windows does not let it be removed.",
        Some(package) => return Ok(package.clone()),
    };
    Err((ItemResult::Skipped, why.to_owned()))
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
                    values: values.clone(),
                });
                ready.push(Item {
                    path: PathBuf::from(setting.title),
                    change: values,
                    ..planned
                });
            }
            Err((result, why)) => run.items.push(entry(setting, result, Some(why))),
        }
        save(run)?;
    }
    Ok(ready)
}

/// Drops the records of the settings that the copy with admin rights neither did nor changed. It
/// has ended by now.
pub(crate) fn drop_unchanged_records(
    registry: &SettingsRegistry,
    items: &[Item],
    entries: &[RunItem],
    run: &mut Run,
) {
    for item in items {
        let Some(setting) = setting(&item.target) else {
            continue;
        };
        let done = entries
            .iter()
            .any(|entry| entry.target == item.target && entry.result == ItemResult::Done);
        if !done && !is_changed(setting, registry, &item.change) {
            run.changed_settings
                .retain(|changed| changed.target != item.target);
        }
    }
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
        freed_memory_bytes: None,
        recycled_bytes: None,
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

/// The same for an undo. A value that is back already is left out; one that cannot go back keeps
/// the whole setting as it is.
fn still_to_put_back(
    setting: &'static Setting,
    registry: &SettingsRegistry,
    planned: &Item,
) -> Result<Vec<SettingChange>, (ItemResult, String)> {
    if planned.change.is_empty() {
        return Err((
            ItemResult::Failed,
            "The plan names no value of it.".to_owned(),
        ));
    }
    let to_write = still_to_write(setting, registry, &planned.change).map_err(|kept| {
        let result = match kept {
            Kept::IsBack | Kept::Changed => ItemResult::Skipped,
            Kept::Unknown | Kept::NotAllowed | Kept::Unreadable(_) => ItemResult::Failed,
        };
        (result, kept.to_string())
    })?;
    Ok(to_write
        .into_iter()
        .map(|(_, change)| change.clone())
        .collect())
}
