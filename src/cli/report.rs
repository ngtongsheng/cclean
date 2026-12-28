//! Text for plans and runs.

use cclean::{Approval, Item, ItemResult, LauncherUpdate, ModelCleanReport, Run, RunState};
use comfy_table::{Table, presets::ASCII_FULL};

use super::output::human_bytes;

pub fn table(header: &[&str]) -> Table {
    let mut table = Table::new();
    table.load_style(ASCII_FULL);
    table.set_header(header.to_vec());
    table
}

pub fn items(items: &[Item]) -> String {
    let mut table = table(&["Target", "Size", "Approval", "Path"]);
    for item in items {
        let approval = match &item.approval {
            Approval::Free => "free".to_owned(),
            Approval::Ask { reason } => format!("ask: {reason}"),
        };
        table.add_row(vec![
            item.target.clone(),
            human_bytes(item.bytes),
            approval,
            item.path.display().to_string(),
        ]);
    }
    let total = items.iter().map(|item| item.bytes).sum();
    format!("{table}\nTotal: {}\n", human_bytes(total))
}

/// The items, and for models what happens to the scripts that name them.
pub fn preview(chosen: &[Item], models: Option<&ModelCleanReport>) -> String {
    let mut text = items(chosen);
    if let Some(models) = models {
        for update in &models.launcher_updates {
            text.push_str(&launcher_line("Repoint", update));
        }
        for failure in &models.failed {
            text.push_str(&format!(
                "Will fail: {}: {}\n",
                failure.path.display(),
                failure.error
            ));
        }
    }
    text
}

/// The models with who uses them.
pub fn models(items: &[Item]) -> String {
    let mut table = table(&["Size", "Active", "Model", "Launchers"]);
    for item in items {
        let Some(model) = &item.model else {
            continue;
        };
        let launchers: Vec<String> = model
            .launchers
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        table.add_row(vec![
            human_bytes(item.bytes),
            if model.active { "yes" } else { "no" }.to_owned(),
            item.path.display().to_string(),
            launchers.join(", "),
        ]);
    }
    format!("{table}\n")
}

fn launcher_line(word: &str, update: &LauncherUpdate) -> String {
    format!(
        "{word}: {} -> {} (backup {})\n",
        update.launcher.display(),
        update.to.display(),
        update.backup.display()
    )
}

pub fn run(run: &Run) -> String {
    let mut table = table(&["Target", "Result", "Freed", "Path", "Why not"]);
    for item in &run.items {
        let result = match item.result {
            ItemResult::Done => "done",
            ItemResult::Skipped => "skipped",
            ItemResult::Failed => "failed",
        };
        table.add_row(vec![
            item.target.clone(),
            result.to_owned(),
            human_bytes(item.freed_bytes),
            item.path.display().to_string(),
            item.error.clone().unwrap_or_default(),
        ]);
    }
    let launchers: String = run
        .launcher_updates
        .iter()
        .map(|update| launcher_line("Repointed", update))
        .collect();
    format!(
        "{table}\n{launchers}Run {}: {}. Freed: {}.\n",
        run.run,
        state(run.state),
        human_bytes(run.freed_bytes)
    )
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
