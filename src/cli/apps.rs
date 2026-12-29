use std::path::PathBuf;

use cclean::{AppEntry, Listing, list_apps};
use serde::Serialize;

use super::CliError;
use super::output;
use super::report;
use super::session::Session;
use super::style::Paint;

#[derive(Serialize)]
struct Apps<'a> {
    apps: Vec<App<'a>>,
    not_listed: NotListed,
}

#[derive(Serialize)]
struct App<'a> {
    id: &'a str,
    name: Option<&'a str>,
    publisher: Option<&'a str>,
    version: Option<&'a str>,
    bytes: Option<u64>,
    folder: Option<&'a PathBuf>,
}

impl<'a> From<&'a AppEntry> for App<'a> {
    fn from(entry: &'a AppEntry) -> Self {
        Self {
            id: &entry.id,
            name: entry.name.as_deref(),
            publisher: entry.publisher.as_deref(),
            version: entry.version.as_deref(),
            bytes: entry.bytes,
            folder: entry.folder.as_ref(),
        }
    }
}

#[derive(Serialize)]
struct NotListed {
    entertainment: usize,
    system: usize,
}

pub fn run(json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let entries = session
        .roots
        .apps
        .entries()
        .map_err(|err| CliError::Failed(err.to_string()))?;
    let listing: Listing = list_apps(entries);
    if json {
        return output::json(&Apps {
            apps: listing.apps.iter().map(App::from).collect(),
            not_listed: NotListed {
                entertainment: listing.entertainment,
                system: listing.system,
            },
        });
    }
    output::line(report::apps(&listing, paths, Paint::stdout()).trim_end())
}
