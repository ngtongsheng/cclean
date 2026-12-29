//! `debloat`, the list of Windows settings that can go off. With ids it turns those off.

use std::time::SystemTime;

use cclean::{FoundSetting, Item, SETTINGS, SettingsListing, list_settings, setting, setting_item};
use clap::Args;
use serde::Serialize;

use super::CliError;
use super::selection::{Selection, closest};
use super::session::Session;
use super::style::Paint;
use super::{action, output, report};

#[derive(Debug, Args)]
pub struct DebloatArgs {
    /// Settings from cclean debloat to turn off; this always needs a yes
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

/// The items that turn off the settings of `ids`, each once and without those that are off.
pub fn selection(ids: &[String], session: &Session) -> Result<Selection, CliError> {
    let registry = session.roots.settings();
    let mut items: Vec<Item> = Vec::new();
    for id in ids {
        let setting = setting(id).ok_or_else(|| unknown(id))?;
        let item = setting_item(setting, &registry)
            .map_err(|err| CliError::Failed(format!("\"{id}\" could not be read: {err}")))?;
        let Some(item) = item else {
            continue;
        };
        if setting.admin {
            return Err(CliError::Usage(format!(
                "\"{id}\" needs admin rights, and cclean cannot turn such a setting off yet"
            )));
        }
        if !items.contains(&item) {
            items.push(item);
        }
    }
    Ok(Selection {
        items,
        repoint_to: None,
    })
}

/// The text when none of `ids` is on.
pub fn off_already(ids: &[String]) -> String {
    format!("Off already: {}. Nothing was changed.", ids.join(", "))
}

fn unknown(id: &str) -> CliError {
    CliError::Usage(format!(
        "unknown setting \"{id}\"{} `cclean debloat` lists all settings",
        closest(id, SETTINGS.iter().map(|setting| setting.id))
    ))
}

fn list(session: &Session, json: bool) -> Result<(), CliError> {
    let listing: SettingsListing = list_settings(&session.roots.settings());
    if json {
        return output::json(&Debloat {
            items: listing.items.iter().map(Entry::from).collect(),
            unreadable: listing.unreadable,
        });
    }
    output::line(report::settings(&listing, Paint::stdout()).trim_end())
}
