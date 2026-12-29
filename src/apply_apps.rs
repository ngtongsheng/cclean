//! The `apps` items of a plan, one after the other. Each app is looked up again right before its
//! uninstaller starts, because an earlier one can have changed it.

use std::path::Path;

use crate::apply::Workplace;
use crate::apps::{
    AppEntry, Offer, Patience, RegistryError, Removal, offer, own_folder, uninstall,
    uninstall_command, uninstaller_folder,
};
use crate::clean::{program_using, running_models};
use crate::history::{ItemResult, RemovedApp, Run, RunItem};
use crate::roots::Roots;
use crate::scan::measure_entry;
use crate::state::StateError;
use crate::target::{Item, PlannedApp};

/// Removes the apps of `items`. `save` gets the run with the apps in it before the first
/// uninstaller starts, and again after each one. Returns whether something was removed.
pub(crate) fn apply_apps(
    workplace: Workplace<'_>,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let known = known_apps(workplace.roots, items);
    if let Ok(apps) = &known {
        run.apps.clone_from(apps);
        save(run)?;
    }
    let mut removed_something = false;
    for planned in items {
        let entry = match &known {
            Ok(apps) => remove(workplace, apps, planned),
            // Without the names of the apps in the run, nothing starts.
            Err(err) => entry(planned, ItemResult::Failed, format!("{err}")),
        };
        removed_something |= entry.result == ItemResult::Done || entry.freed_bytes > 0;
        run.freed_bytes += entry.freed_bytes;
        run.items.push(entry);
        save(run)?;
    }
    Ok(removed_something)
}

/// The apps of `items` that are installed now.
fn known_apps(roots: &Roots, items: &[Item]) -> Result<Vec<RemovedApp>, RegistryError> {
    let entries = roots.apps.entries()?;
    let planned = items
        .iter()
        .filter_map(|item| item.app.as_ref().map(|app| (&item.path, app)));
    Ok(planned
        .filter_map(|(path, app)| Some((path, entries.iter().find(|entry| entry.id == app.id)?)))
        .map(|(path, entry)| RemovedApp {
            id: entry.id.clone(),
            // As the item of the run names it, also when the app was renamed after the plan.
            name: path.to_string_lossy().into_owned(),
            key: entry.key().to_owned(),
            folder: entry.folder.clone(),
            uninstaller_folder: uninstaller_folder(entry, roots),
            entertainment: offer(entry) == Offer::Entertainment,
        })
        .collect())
}

fn remove(workplace: Workplace<'_>, known: &[RemovedApp], planned: &Item) -> RunItem {
    let Workplace {
        roots,
        protected,
        place,
        ..
    } = workplace;
    let skipped = |why: &str| entry(planned, ItemResult::Skipped, why);
    let failed = |why: String| entry(planned, ItemResult::Failed, why);

    let Some(app) = &planned.app else {
        return failed("The plan does not say which app this is.".to_owned());
    };
    let entries = match roots.apps.entries() {
        Ok(entries) => entries,
        Err(err) => return failed(err.to_string()),
    };
    let current = entries.iter().find(|entry| entry.id == app.id);
    let Some(current) = current.filter(|_| known.iter().any(|known| known.id == app.id)) else {
        return skipped("It is no longer installed.");
    };
    if !is_as_planned(current, planned, app) || matches!(offer(current), Offer::System(_)) {
        return skipped("It changed after the plan was made. Make a new plan.");
    }
    let command = match uninstall_command(current, roots) {
        Ok(command) => command,
        Err(why) => return failed(why),
    };
    if command.to_string() != app.program {
        return skipped("Another program would run than the plan says. Make a new plan.");
    }
    if let Some(why) = runs_a_model(workplace, current) {
        return failed(why);
    }

    let folder = own_folder(current, &entries, roots, protected);
    let before = folder.map_or(0, |folder| measure_entry(folder).0);
    let removal = uninstall(&command, &app.id, &roots.apps, place, Patience::default());
    let (result, error) = match removal {
        Removal::Gone => (ItemResult::Done, None),
        Removal::GoneAfterRestart => (
            ItemResult::Done,
            Some("Windows wants a restart to finish removing it.".to_owned()),
        ),
        Removal::StillInstalled(why) => (ItemResult::Failed, Some(why.to_string())),
    };
    RunItem {
        target: planned.target.clone(),
        path: planned.path.clone(),
        result,
        freed_bytes: folder.map_or(0, |folder| freed(folder, before)),
        freed_memory_bytes: None,
        recycled_bytes: None,
        error,
    }
}

/// What the person said yes to is still what is there.
fn is_as_planned(current: &AppEntry, planned: &Item, app: &PlannedApp) -> bool {
    current.name.as_deref().map(Path::new) == Some(planned.path.as_path())
        && current.publisher == app.publisher
        && current.version == app.version
        && current.uninstall == app.uninstall
        && current.quiet_uninstall == app.quiet_uninstall
}

/// Why `app` must stay: a program with a loaded AI model, or the model, lies in its folders.
fn runs_a_model(workplace: Workplace<'_>, app: &AppEntry) -> Option<String> {
    let running = match running_models(workplace.place) {
        Ok(running) => running,
        Err(err) => return Some(format!("It can have an AI model loaded, and {err}.")),
    };
    [app.folder.clone(), uninstaller_folder(app, workplace.roots)]
        .iter()
        .flatten()
        .find_map(|folder| program_using(&running, &[], folder))
        .map(|used| {
            format!(
                "A running program has an AI model loaded and uses {}. End it first.",
                used.display()
            )
        })
}

/// A part that cannot be read may still be there, so then nothing counts as freed.
fn freed(folder: &Path, before: u64) -> u64 {
    match measure_entry(folder) {
        (after, 0) => before.saturating_sub(after),
        _ => 0,
    }
}

fn entry(planned: &Item, result: ItemResult, error: impl Into<String>) -> RunItem {
    RunItem {
        target: planned.target.clone(),
        path: planned.path.clone(),
        result,
        freed_bytes: 0,
        freed_memory_bytes: None,
        recycled_bytes: None,
        error: Some(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn only_what_is_really_gone_counts_as_freed() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Tool");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("tool.exe"), [0; 30]).unwrap();
        fs::write(folder.join("settings.ini"), [0; 12]).unwrap();
        let before = measure_entry(&folder).0;
        assert_eq!(freed(&folder, before), 0);

        fs::remove_file(folder.join("tool.exe")).unwrap();
        assert_eq!(freed(&folder, before), 30);
        fs::write(folder.join("log.txt"), [0; 100]).unwrap();
        assert_eq!(freed(&folder, before), 0);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(freed(&folder, before), 42);
    }
}
