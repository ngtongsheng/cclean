//! Text for what was found, plans and runs.

use std::path::Path;

use cclean::{
    AI_MODELS, Approval, Item, ItemResult, LauncherUpdate, ModelCleanReport, ProtectedPaths, Run,
    RunItem, RunState, targets,
};

use super::layout::{self, Block, Row};
use super::output::human_bytes;
use super::style::Paint;

/// Which rows list what is in them.
#[derive(Debug, Clone, Copy)]
pub struct Show {
    pub paths: bool,
    /// Models are picked by path, so a person has to see them.
    pub models: bool,
}

/// Each file once: a model inside a cache folder that is listed too counts with the folder.
pub fn counted(items: &[Item]) -> Vec<&Item> {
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
        .collect()
}

/// What is free and what needs a yes, biggest first. Empty when nothing takes space.
pub fn items(items: &[Item], show: Show, paint: Paint) -> String {
    // A chosen model is listed even when its cache folder is, because it was picked by path.
    let listed: Vec<&Item> = if show.models {
        items.iter().collect()
    } else {
        counted(items)
    };
    let total = counted(items);
    let blocks: Vec<Block> = [("Free to clean", true), ("Needs your yes", false)]
        .into_iter()
        .filter_map(|(title, free)| {
            let wanted = |item: &&Item| (item.approval == Approval::Free) == free;
            let bytes = total.iter().copied().filter(wanted).map(|i| i.bytes).sum();
            let rows = rows(listed.iter().copied().filter(wanted), show);
            (!rows.is_empty()).then_some(Block { title, bytes, rows })
        })
        .collect();
    layout::blocks(&blocks, paint)
}

fn rows<'a>(items: impl Iterator<Item = &'a Item> + Clone, show: Show) -> Vec<Row> {
    let mut rows: Vec<Row> = targets()
        .filter_map(|target| {
            let mut found: Vec<&Item> = items
                .clone()
                .filter(|item| item.target == target.id && item.bytes > 0)
                .collect();
            if found.is_empty() {
                return None;
            }
            found.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
            let is_models = target.id == AI_MODELS;
            let note = match found.len() {
                1 => String::new(),
                count if is_models => format!("{count} files"),
                count => format!("{count} folders"),
            };
            let details = if show.paths || (show.models && is_models) {
                found.iter().flat_map(|item| details(item)).collect()
            } else {
                Vec::new()
            };
            Some(Row {
                label: target.title.to_owned(),
                bytes: found.iter().map(|item| item.bytes).sum(),
                note,
                details,
            })
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.bytes));
    rows
}

fn details(item: &Item) -> Vec<String> {
    let mut lines = vec![path_line(item.bytes, &item.path)];
    if let Some(model) = &item.model {
        match model.active {
            Some(true) => lines.push("  in use by a running program".to_owned()),
            None => lines.push("  unknown whether a running program uses it".to_owned()),
            Some(false) => {}
        }
        for launcher in &model.launchers {
            lines.push(format!("  used by {}", launcher.display()));
        }
    }
    lines
}

fn path_line(bytes: u64, path: &Path) -> String {
    format!("{:>9}  {}", human_bytes(bytes), path.display())
}

/// What would be done, and for models what happens to the scripts that name them.
pub fn preview(
    chosen: &[Item],
    models: Option<&ModelCleanReport>,
    paths: bool,
    paint: Paint,
) -> String {
    let show = Show {
        paths,
        models: true,
    };
    let mut text = items(chosen, show, paint);
    if text.is_empty() {
        text.push_str("Nothing that takes space.\n");
    }
    if let Some(models) = models {
        for update in &models.launcher_updates {
            text.push_str(&launcher_line("Repoint", update));
        }
        for failure in &models.failed {
            let line = format!("Will fail: {}: {}", failure.path.display(), failure.error);
            text.push_str(&format!("{}\n", paint.bad(&line)));
        }
    }
    text
}

fn launcher_line(word: &str, update: &LauncherUpdate) -> String {
    format!(
        "{word}: {} -> {} (backup {})\n",
        update.launcher.display(),
        update.to.display(),
        update.backup.display()
    )
}

/// Freed space by target, one line for files in use, and each failure with its reason.
pub fn run(run: &Run, paths: bool, paint: Paint) -> String {
    let mut rows: Vec<Row> = targets()
        .filter_map(|target| {
            let freed: Vec<&RunItem> = run
                .items
                .iter()
                .filter(|item| item.target == target.id && item.freed_bytes > 0)
                .collect();
            let details = if paths {
                freed
                    .iter()
                    .map(|item| path_line(item.freed_bytes, &item.path))
                    .collect()
            } else {
                Vec::new()
            };
            (!freed.is_empty()).then(|| Row {
                label: target.title.to_owned(),
                bytes: freed.iter().map(|item| item.freed_bytes).sum(),
                note: String::new(),
                details,
            })
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.bytes));
    let block = Block {
        title: "Freed",
        bytes: run.freed_bytes,
        rows,
    };
    let mut text = layout::blocks(&[block], paint);
    text.push_str(&left(run));
    for item in &run.items {
        if item.result == ItemResult::Failed {
            let line = format!(
                "Failed: {}: {}: {}",
                title(&item.target),
                item.path.display(),
                item.error.as_deref().unwrap_or("no reason given")
            );
            text.push_str(&format!("{}\n", paint.bad(&line)));
        }
    }
    for update in &run.launcher_updates {
        text.push_str(&launcher_line("Repointed", update));
    }
    text.push_str(&format!("Run {}: {}.\n", run.run, state(run.state)));
    text
}

/// What was skipped: files in use in one line, other reasons once for each target.
fn left(run: &Run) -> String {
    let mut in_use = 0;
    let mut others: Vec<(String, usize)> = Vec::new();
    for item in &run.items {
        if item.result != ItemResult::Skipped {
            continue;
        }
        let error = item.error.as_deref().unwrap_or_default();
        // Windows error 5 (access denied) and 32 (used by another process).
        if error.ends_with("(os error 5)") || error.ends_with("(os error 32)") {
            in_use += 1;
            continue;
        }
        let reason = format!("{}: {error}", title(&item.target));
        match others.iter_mut().find(|(known, _)| *known == reason) {
            Some((_, count)) => *count += 1,
            None => others.push((reason, 1)),
        }
    }
    let mut text = match in_use {
        0 => String::new(),
        1 => "1 file in use was left\n".to_owned(),
        count => format!("{count} files in use were left\n"),
    };
    for (reason, count) in others {
        let times = if count > 1 {
            format!(" ({count})")
        } else {
            String::new()
        };
        text.push_str(&format!("Left: {reason}{times}\n"));
    }
    text
}

fn title(id: &str) -> &str {
    targets()
        .find(|target| target.id == id)
        .map_or(id, |target| target.title)
}

pub fn state(state: RunState) -> &'static str {
    match state {
        RunState::Running => "running",
        RunState::Done => "done",
        RunState::Partial => "partial",
        RunState::Failed => "failed",
        RunState::Interrupted => "interrupted",
    }
}
