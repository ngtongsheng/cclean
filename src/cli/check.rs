use std::time::SystemTime;

use cclean::{
    AI_MODELS, Approval, Disk, Group, Item, ProtectedPaths, Target, disk_of, find_items, targets,
};
use clap::Args;
use serde::Serialize;

use super::CliError;
use super::output::{self, human_bytes};
use super::session::Session;
use super::{report, selection};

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

pub fn run(args: &CheckArgs, json: bool) -> Result<(), CliError> {
    let ids = selection::target_ids(&args.targets)?;
    let session = Session::from_env()?;
    let findings = find_items(&session.roots, &ids, SystemTime::now(), |_| {});
    let checked: Vec<Checked> = targets()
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
    let mut text = String::new();
    // Named targets are few enough to list what is in them.
    if !args.targets.is_empty() {
        for checked in &check.targets {
            if checked.items.is_empty() {
                continue;
            }
            if checked.target.id == AI_MODELS {
                text.push_str(&report::models(&checked.items));
            } else {
                text.push_str(&report::items(&checked.items));
            }
        }
    }
    text.push_str(&render(&check));
    output::line(text.trim_end())
}

/// Each file once: a model inside a cache folder that is checked too counts with the folder.
fn total_bytes(items: &[Item]) -> u64 {
    let caches = ProtectedPaths::new(
        items
            .iter()
            .filter(|item| matches!(item.target.as_str(), "huggingface" | "torch"))
            .map(|item| item.path.clone())
            .collect(),
    );
    items
        .iter()
        .filter(|item| item.target != AI_MODELS || !caches.protects(&item.path))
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

fn render(check: &Check) -> String {
    let mut table = report::table(&["Target", "Title", "Free", "Needs yes"]);
    for checked in &check.targets {
        table.add_row(vec![
            checked.target.id.to_owned(),
            checked.target.title.to_owned(),
            human_bytes(bytes(&checked.items, true)),
            human_bytes(bytes(&checked.items, false)),
        ]);
    }
    let mut text = format!(
        "{table}\nTotal: {}. `cclean run` would clean {}.\n",
        human_bytes(check.total_bytes),
        human_bytes(check.free_bytes)
    );
    if let Some(disk) = check.disk {
        text.push_str(&format!(
            "Disk: {} free of {}.\n",
            human_bytes(disk.available),
            human_bytes(disk.total)
        ));
    }
    if check.skipped_dirs > 0 {
        text.push_str(&format!(
            "Folders that could not be read: {}.\n",
            check.skipped_dirs
        ));
    }
    text.push_str("Nothing was changed.\n");
    text
}
