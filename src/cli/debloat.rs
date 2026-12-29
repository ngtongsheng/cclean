//! `debloat`, the list of Windows settings that can go off.

use cclean::{FoundSetting, SettingsListing, list_settings};
use serde::Serialize;

use super::CliError;
use super::session::Session;
use super::style::Paint;
use super::{output, report};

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

pub fn run(json: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let listing: SettingsListing = list_settings(&session.roots.settings());
    if json {
        return output::json(&Debloat {
            items: listing.items.iter().map(Entry::from).collect(),
            unreadable: listing.unreadable,
        });
    }
    output::line(report::settings(&listing, Paint::stdout()).trim_end())
}
