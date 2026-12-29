//! The Store apps of a run that can be installed again, and installing them. Which app an id stands
//! for, and where the Store has it, is compiled in; a run only names ids of that list.

use std::path::{Path, PathBuf};

use super::{NotPutBack, note};
use crate::debloat::{Packages, StoreApp, package_of, store_app};
use crate::history::{ItemResult, RemovedStoreApp, Run, RunItem};
use crate::roots::Roots;
use crate::state::StateError;
use crate::target::{Approval, Item};

const COMES_BACK: &str = "It installs the app again from the Store, in its newest version and \
                          without its old data. winget accepts the agreements of the Store for you.";

/// One item for each app of `removed` that is not there and that the Store has. Why others stay
/// goes to `left`; one that is installed again is not worth a word.
pub(super) fn undo_items(
    removed: &[RemovedStoreApp],
    packages: &Packages,
    left: &mut Vec<NotPutBack>,
) -> Vec<Item> {
    if removed.is_empty() {
        return Vec::new();
    }
    let installed = packages.list();
    let mut items: Vec<Item> = Vec::new();
    for RemovedStoreApp { target, .. } in removed {
        let Some(app) = store_app(target) else {
            note(left, target, "cclean does not know this app.".to_owned());
            continue;
        };
        if app.store_id.is_none() {
            let why = "The Store no longer has this app, so it cannot come back.";
            note(left, target, why.to_owned());
            continue;
        }
        match &installed {
            Err(err) => note(
                left,
                target,
                format!("The Store apps could not be read: {err}"),
            ),
            Ok(now) if package_of(app, now).is_some() => {}
            Ok(_) if items.iter().any(|item| item.target == app.id) => {}
            Ok(_) => items.push(item(app.id, app.title)),
        }
    }
    items
}

fn item(id: &str, title: &str) -> Item {
    Item {
        target: id.to_owned(),
        path: PathBuf::from(title),
        bytes: 0,
        newest: None,
        unlisted: false,
        approval: Approval::Ask {
            reason: COMES_BACK.to_owned(),
        },
        model: None,
        app: None,
        autostart: None,
        change: Vec::new(),
        package: None,
        startup: None,
    }
}

/// Installs the apps of `items` one after the other. `undone` is the run that removed them. Returns
/// whether one is back.
pub(crate) fn install_store_apps(
    roots: &Roots,
    packages: &Packages,
    undone: &Run,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let winget = roots
        .local_appdata
        .join(r"Microsoft\WindowsApps\winget.exe");
    let mut installed_something = false;
    for planned in items {
        let Some(app) = store_app(&planned.target) else {
            continue;
        };
        let (result, error) = install_one(app, packages, &winget, undone);
        installed_something |= result == ItemResult::Done;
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
    Ok(installed_something)
}

fn install_one(
    app: &StoreApp,
    packages: &Packages,
    winget: &Path,
    undone: &Run,
) -> (ItemResult, Option<String>) {
    let failed = |why: String| (ItemResult::Failed, Some(why));
    if !undone
        .removed_store_apps
        .iter()
        .any(|it| it.target == app.id)
    {
        return failed("The run that it undoes did not remove it.".to_owned());
    }
    match packages.list() {
        Err(err) => failed(format!("The Store apps could not be read: {err}")),
        Ok(now) if package_of(app, &now).is_some() => (
            ItemResult::Skipped,
            Some("It is installed again already.".to_owned()),
        ),
        Ok(_) => match packages.install(app, winget) {
            Ok(()) => (ItemResult::Done, None),
            Err(why) => failed(why),
        },
    }
}
