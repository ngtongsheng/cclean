use std::path::PathBuf;
use std::time::SystemTime;

use cclean::{AppEntry, Item, Listing, Offer, app_item, list_apps, offer};
use clap::{Args, Subcommand};
use serde::Serialize;

use super::CliError;
use super::selection::Selection;
use super::session::Session;
use super::style::Paint;
use super::{action, output, report};

#[derive(Debug, Args)]
pub struct AppsArgs {
    #[command(subcommand)]
    pub action: Option<AppsAction>,
}

#[derive(Debug, Subcommand)]
pub enum AppsAction {
    /// Remove the named apps with their own uninstallers; this always needs a yes
    Remove(RemoveArgs),
}

#[derive(Debug, Args)]
pub struct RemoveArgs {
    /// The whole name of an installed app, or its id from cclean apps --paths
    #[arg(value_name = "APP", required = true)]
    pub apps: Vec<String>,
}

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

pub fn run(args: &AppsArgs, json: bool, paths: bool) -> Result<(), CliError> {
    match &args.action {
        None => list(json, paths),
        Some(AppsAction::Remove(remove)) => {
            let session = Session::from_env()?;
            let made = SystemTime::now();
            let selection = selection(&remove.apps, &session)?;
            action::carry_out(&session, selection, made, json, paths)
        }
    }
}

/// The items that remove the apps of `names`, each app once.
pub fn selection(names: &[String], session: &Session) -> Result<Selection, CliError> {
    let entries = entries(session)?;
    let mut items: Vec<Item> = Vec::new();
    for name in names {
        let entry = find(name, &entries)?;
        let item = app_item(entry, &session.roots)
            .map_err(|why| CliError::Usage(format!("\"{name}\": {why}")))?;
        if !items.contains(&item) {
            items.push(item);
        }
    }
    Ok(Selection {
        items,
        repoint_to: None,
    })
}

/// The one app with this id or this whole name, in any case. No error names an app that the
/// caller did not name: it could be an entertainment app.
fn find<'a>(wanted: &str, entries: &'a [AppEntry]) -> Result<&'a AppEntry, CliError> {
    let lower = wanted.trim().to_lowercase();
    let mut found: Vec<&AppEntry> = entries
        .iter()
        .filter(|entry| entry.id.to_lowercase() == lower)
        .collect();
    if found.is_empty() {
        found = entries
            .iter()
            .filter(|entry| {
                let name = entry.name.as_deref();
                name.is_some_and(|name| name.to_lowercase() == lower)
            })
            .collect();
    }
    let is_for_removal = |entry: &&&AppEntry| !matches!(offer(entry), Offer::System(_));
    let for_removal: Vec<&AppEntry> = found.iter().filter(is_for_removal).copied().collect();
    let problem = match (
        for_removal.as_slice(),
        found.first().map(|entry| offer(entry)),
    ) {
        ([entry], _) => return Ok(entry),
        ([], Some(Offer::System(why))) => format!(
            "\"{wanted}\" is not for removal with cclean: {why}. Windows Settings, Apps, Installed \
             apps shows what Windows itself can remove"
        ),
        ([], _) => format!(
            "no installed app has the whole name or the id \"{wanted}\"; `cclean apps --paths` \
             lists names and ids"
        ),
        (several, _) => {
            let ids: Vec<String> = several.iter().map(|e| format!("\"{}\"", e.id)).collect();
            format!(
                "{} apps have the name \"{wanted}\"; use an id: {}",
                ids.len(),
                ids.join(", ")
            )
        }
    };
    Err(CliError::Usage(problem))
}

fn entries(session: &Session) -> Result<Vec<AppEntry>, CliError> {
    let entries = session.roots.apps.entries();
    entries.map_err(|err| CliError::Failed(err.to_string()))
}

fn list(json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let listing: Listing = list_apps(entries(&session)?);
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
