//! `debloat`, the list of Windows settings that can go off and of built-in Store apps that can be
//! removed. With ids it does that.

use std::time::SystemTime;

use cclean::{
    FoundSetting, FoundStoreApp, Item, Package, Packages, SETTINGS, STORE_APPS, StoreApp,
    list_settings, list_store_apps, package_of, setting, setting_item, store_app, store_app_item,
};
use clap::Args;
use serde::Serialize;

use super::CliError;
use super::selection::{Selection, closest};
use super::session::Session;
use super::style::Paint;
use super::{action, output, report};

#[derive(Debug, Args)]
pub struct DebloatArgs {
    /// Settings to turn off and Store apps to remove, from cclean debloat; this always needs a yes
    #[arg(value_name = "ID")]
    pub ids: Vec<String>,
}

#[derive(Serialize)]
struct Debloat {
    items: Vec<Entry>,
    unreadable: usize,
}

#[derive(Serialize)]
struct Entry {
    id: &'static str,
    kind: &'static str,
    title: &'static str,
    why: &'static str,
    state: &'static str,
    admin: bool,
    undo: bool,
}

impl From<&FoundSetting> for Entry {
    fn from(found: &FoundSetting) -> Self {
        let setting = found.setting;
        Self {
            id: setting.id,
            kind: "setting",
            title: setting.title,
            why: setting.why,
            state: if found.off { "off" } else { "on" },
            admin: setting.admin,
            undo: true,
        }
    }
}

impl From<&FoundStoreApp> for Entry {
    fn from(found: &FoundStoreApp) -> Self {
        let app = found.app;
        Self {
            id: app.id,
            kind: "store_app",
            title: app.title,
            why: app.why,
            state: if found.installed { "on" } else { "off" },
            admin: false,
            undo: app.store_id.is_some(),
        }
    }
}

pub fn run(args: &DebloatArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    if args.ids.is_empty() {
        return list(&session, json);
    }
    let made = SystemTime::now();
    let selection = selection(&args.ids, &session)?;
    if selection.items.is_empty() && !json {
        return output::line(&off_already(&args.ids));
    }
    action::carry_out(&session, selection, made, json, paths)
}

/// The items that turn off the settings and remove the Store apps of `ids`, each once and without
/// those that are off or not installed.
pub fn selection(ids: &[String], session: &Session) -> Result<Selection, CliError> {
    let registry = session.roots.settings();
    if let Some(id) = ids
        .iter()
        .find(|id| setting(id).is_none() && store_app(id).is_none())
    {
        return Err(unknown(id));
    }
    // Windows is asked once, and only when an app is named.
    let packages = if ids.iter().any(|id| store_app(id).is_some()) {
        Packages::at(&session.place)
            .list()
            .map_err(|err| CliError::Failed(format!("the Store apps could not be read: {err}")))?
    } else {
        Vec::new()
    };
    let mut items: Vec<Item> = Vec::new();
    for id in ids {
        let item = if let Some(setting) = setting(id) {
            setting_item(setting, &registry)
                .map_err(|err| CliError::Failed(format!("\"{id}\" could not be read: {err}")))?
        } else if let Some(app) = store_app(id) {
            installed_item(app, &packages)?
        } else {
            None
        };
        let Some(item) = item else {
            continue;
        };
        if !items.contains(&item) {
            items.push(item);
        }
    }
    Ok(Selection {
        items,
        repoint_to: None,
    })
}

/// The item that removes `app`, or `None` when it is not installed.
fn installed_item(app: &StoreApp, packages: &[Package]) -> Result<Option<Item>, CliError> {
    match package_of(app, packages) {
        Some(package) if !package.removable => Err(CliError::Failed(format!(
            "Windows does not let \"{}\" be removed on this PC",
            app.id
        ))),
        package => Ok(package.map(|package| store_app_item(app, package))),
    }
}

/// The text when none of `ids` is on.
pub fn off_already(ids: &[String]) -> String {
    let (settings, apps): (Vec<&str>, Vec<&str>) = ids
        .iter()
        .map(String::as_str)
        .partition(|id| setting(id).is_some());
    let mut text = String::new();
    for (words, ids) in [("Off already", settings), ("Not installed", apps)] {
        if !ids.is_empty() {
            text.push_str(&format!("{words}: {}. ", ids.join(", ")));
        }
    }
    text + "Nothing was changed."
}

fn unknown(id: &str) -> CliError {
    let known = SETTINGS
        .iter()
        .map(|setting| setting.id)
        .chain(STORE_APPS.iter().map(|app| app.id));
    CliError::Usage(format!(
        "unknown id \"{id}\"{} `cclean debloat` lists what it can turn off or remove; other apps can \
         be removed in Windows Settings, under Apps",
        closest(id, known)
    ))
}

fn list(session: &Session, json: bool) -> Result<(), CliError> {
    let settings = list_settings(&session.roots.settings());
    let apps = list_store_apps(&Packages::at(&session.place));
    if json {
        let entries = settings.items.iter().map(Entry::from);
        return output::json(&Debloat {
            items: entries
                .chain(apps.iter().flatten().map(Entry::from))
                .collect(),
            unreadable: settings.unreadable + usize::from(apps.is_err()),
        });
    }
    output::line(report::debloat(&settings, &apps, Paint::stdout()).trim_end())
}
