use std::path::{Component, Path};
use std::time::SystemTime;

use cclean::{
    AI_MODELS, Approval, Disk, Group, Item, LEFTOVERS, ProtectedPaths, Target, disk_of, find_items,
    listed_targets,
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
    let mut findings = {
        let mut line = ProgressLine::new(json);
        find_items(&session.roots, &ids, SystemTime::now(), |progress| {
            line.show(&format!(
                "Looking: {} done, {} found",
                progress.finished.title,
                human_bytes(progress.bytes)
            ));
        })
    };
    findings.items.retain(|item| !item.unlisted);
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
        free_bytes: checked
            .iter()
            .filter(|checked| checked.target.group == Group::Clean)
            .map(|checked| bytes(&checked.items, true))
            .sum(),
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

fn bytes(items: &[Item], free: bool) -> u64 {
    items
        .iter()
        .filter(|item| (item.approval == Approval::Free) == free)
        .map(|item| item.bytes)
        .sum()
}

/// `C:` of the user profile.
fn drive(path: &Path) -> String {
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
    if check.skipped_dirs > 0 {
        text.push_str(&format!(
            "Folders that could not be read: {}.\n",
            check.skipped_dirs
        ));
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
