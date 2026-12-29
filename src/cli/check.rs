use std::path::{Component, Path};
use std::time::SystemTime;

use cclean::{
    AI_MODELS, Disk, Findings, Item, LEFTOVERS, ProtectedPaths, Roots, Target, disk_of, find_items,
    free_bytes, listed_targets,
};
use clap::Args;
use serde::Serialize;

use super::CliError;
use super::output::{self, human_bytes};
use super::progress::ProgressLine;
use super::report::{self, Show};
use super::selection;
use super::session::Session;
use super::style::Paint;

#[derive(Debug, Args)]
pub struct CheckArgs {
    /// Targets from cclean list (default: all)
    #[arg(value_name = "TARGET")]
    pub targets: Vec<String>,
}

#[derive(Serialize)]
struct Check {
    targets: Vec<Checked>,
    total_bytes: u64,
    /// What `run` would clean.
    free_bytes: u64,
    /// The drive of the user profile.
    disk: Option<Disk>,
    skipped_dirs: u64,
}

#[derive(Serialize)]
struct Checked {
    #[serde(flatten)]
    target: &'static Target,
    items: Vec<Item>,
}

pub fn run(args: &CheckArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let ids = selection::target_ids(&args.targets, listed_targets())?;
    let session = Session::from_env()?;
    let findings = {
        let mut line = ProgressLine::new(json);
        find(&session.roots, &ids, |text| line.show(text))
    };
    let checked: Vec<Checked> = listed_targets()
        .filter(|target| ids.contains(&target.id))
        .map(|target| Checked {
            target,
            items: findings
                .items
                .iter()
                .filter(|item| item.target == target.id)
                .cloned()
                .collect(),
        })
        .collect();
    let check = Check {
        total_bytes: total_bytes(&findings.items),
        free_bytes: free_bytes(&findings.items),
        disk: disk_of(&session.roots.user_profile),
        skipped_dirs: findings.skipped_dirs,
        targets: checked,
    };
    if json {
        return output::json(&check);
    }
    let drive = drive(&session.roots.user_profile);
    output::line(render(&check, &args.targets, &drive, paths).trim_end())
}

/// The items of `ids` that cclean tells about. `on_progress` gets a line each time a target is done.
pub(crate) fn find(roots: &Roots, ids: &[&str], mut on_progress: impl FnMut(&str)) -> Findings {
    let mut findings = find_items(roots, ids, SystemTime::now(), |progress| {
        on_progress(&format!(
            "Looking: {} done, {} found",
            progress.finished.title,
            human_bytes(progress.bytes)
        ));
    });
    findings.items.retain(|item| !item.unlisted);
    findings
}

/// `None` when all could be read.
pub(crate) fn unread(skipped_dirs: u64) -> Option<String> {
    (skipped_dirs > 0).then(|| format!("Folders that could not be read: {skipped_dirs}."))
}

/// Each file once, see `report::counted`. A cache inside a leftover counts with the leftover.
fn total_bytes(items: &[Item]) -> u64 {
    let (leftovers, others): (Vec<&Item>, Vec<&Item>) = report::counted(items)
        .into_iter()
        .partition(|item| item.target == LEFTOVERS);
    let folders = ProtectedPaths::new(leftovers.iter().map(|item| item.path.clone()).collect());
    let others = others
        .into_iter()
        .filter(|item| !item.path.is_absolute() || !folders.protects(&item.path));
    leftovers
        .iter()
        .copied()
        .chain(others)
        .map(|item| item.bytes)
        .sum()
}

/// `C:` of the user profile.
pub(crate) fn drive(path: &Path) -> String {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => prefix.as_os_str().to_string_lossy().into_owned(),
        _ => "Disk:".to_owned(),
    }
}

fn render(check: &Check, named: &[String], drive: &str, paths: bool) -> String {
    let mut text = String::new();
    if let Some(disk) = check.disk {
        text.push_str(&format!(
            "{drive} {} free of {}\n\n",
            human_bytes(disk.available),
            human_bytes(disk.total)
        ));
    }
    let items: Vec<Item> = check
        .targets
        .iter()
        .flat_map(|checked| checked.items.iter().cloned())
        .collect();
    let is_named = |id: &str| named.iter().any(|name| name == id);
    let show = Show {
        paths,
        picks: is_named(AI_MODELS) || is_named(LEFTOVERS),
    };
    let found = report::items(&items, show, Paint::stdout());
    if found.is_empty() {
        text.push_str("Nothing that takes space.\n");
    } else {
        text.push_str(&found);
        text.push('\n');
    }
    if let Some(unread) = unread(check.skipped_dirs) {
        text.push_str(&format!("{unread}\n"));
    }
    if found.is_empty() {
        return text;
    }
    if is_named(AI_MODELS) {
        text.push_str("Delete a model: cclean clean ai-models --item <path>\n");
    }
    if is_named(LEFTOVERS) {
        text.push_str("Delete a leftover: cclean clean leftovers --item <path>\n");
    }
    if show.picks {
        return text;
    }
    if !named.is_empty() {
        text.push_str(&format!("Clean these: cclean clean {}\n", named.join(" ")));
    } else if check.free_bytes > 0 {
        text.push_str("Clean the free part: cclean run\n");
    }
    text
}
