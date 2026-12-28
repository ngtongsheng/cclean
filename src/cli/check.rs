use std::time::SystemTime;

use cclean::{Approval, Disk, Group, Item, Target, disk_of, find_items, targets};
use serde::Serialize;

use super::CliError;
use super::output::{self, human_bytes};
use super::report;
use super::session::Session;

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

pub fn run(json: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let ids: Vec<&str> = targets().map(|target| target.id).collect();
    let findings = find_items(&session.roots, &ids, SystemTime::now(), |_| {});
    let checked: Vec<Checked> = targets()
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
        total_bytes: findings.items.iter().map(|item| item.bytes).sum(),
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
    output::line(render(&check).trim_end())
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
