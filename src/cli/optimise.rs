//! `optimise`: empties caches that Windows fills again by itself, and runs repairs of Windows.

use std::time::SystemTime;

use cclean::{
    COMPONENT_CLEANUP, Group, Item, ItemResult, RunItem, Target, is_optimise, optimise_items,
    targets,
};
use clap::Args;

use super::CliError;
use super::selection::{Selection, closest};
use super::session::Session;
use super::{action, output};

#[derive(Debug, Args)]
pub struct OptimiseArgs {
    /// flush-dns, icon-cache, component-cleanup, system-files or trim (default: all that is free)
    #[arg(value_name = "ID")]
    pub ids: Vec<String>,
}

pub fn run(args: &OptimiseArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let made = SystemTime::now();
    let selection = selection(&args.ids, &session)?;
    if selection.items.is_empty() && !json {
        return output::line("Nothing was changed.");
    }
    action::carry_out(&session, selection, made, json, paths)
}

/// The items of `names`, each once. Without a name the free ones.
pub fn selection(names: &[String], session: &Session) -> Result<Selection, CliError> {
    let known = || targets().filter(|target| target.group == Group::Optimise);
    let mut ids: Vec<&str> = Vec::new();
    for name in names {
        let target = known()
            .find(|target| target.id == name)
            .ok_or_else(|| unknown(name, known()))?;
        if !ids.contains(&target.id) {
            ids.push(target.id);
        }
    }
    if names.is_empty() {
        ids = known()
            .filter(|target| !target.admin)
            .map(|target| target.id)
            .collect();
    }
    Ok(Selection {
        items: optimise_items(&session.roots, &session.place, &ids),
        repoint_to: None,
    })
}

fn unknown(name: &str, known: impl Iterator<Item = &'static Target>) -> CliError {
    CliError::Usage(format!(
        "unknown optimise item \"{name}\"{} `cclean list` shows all targets",
        closest(name, known.map(|target| target.id))
    ))
}

/// What would be done, with the reason for a person. Empty for an item of another kind.
pub fn block(item: &Item) -> String {
    targets()
        .find(|target| target.id == item.target && is_optimise(target.id))
        .map_or_else(String::new, |target| {
            let word = if target.admin { "Run" } else { "Empty" };
            format!("{word}: {}\n  {}\n", target.title, target.why)
        })
}

/// The line for what was done. Of a cache that took space, that is told with the freed space.
pub fn result(item: &RunItem) -> String {
    targets()
        .find(|target| target.id == item.target && is_optimise(target.id))
        .filter(|_| item.result == ItemResult::Done)
        .map_or_else(String::new, |target| {
            if !target.admin {
                return match item.freed_bytes {
                    0 => format!("Emptied: {}\n", target.title),
                    _ => String::new(),
                };
            }
            // A repair that is done can still want a restart.
            let note = item.error.as_deref().unwrap_or_default();
            let line = format!("Done: {}. {note}", target.title);
            format!("{}\n", line.trim_end())
        })
}

/// What stands beside the freed space of a target.
pub fn freed_note(id: &str) -> &'static str {
    // It is how much free space the drive gained, and other programs write too.
    if id == COMPONENT_CLEANUP { "about" } else { "" }
}
