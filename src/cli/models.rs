use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;

use clap::{Args, Subcommand};
use comfy_table::{ColumnConstraint, ContentArrangement, Table, Width, presets::ASCII_FULL};

use cclean::{
    ModelCleanReport, ModelError, ModelFile, ModelsReport, ProtectedPaths, Roots, delete_models,
    list_models, running_model_paths,
};

use super::CliError;
use super::output::human_bytes;

const MODEL_MIN_WIDTH: u16 = 24;
const SIZE_MIN_WIDTH: u16 = 10;

#[derive(Debug, Args)]
pub struct ModelsArgs {
    #[command(subcommand)]
    pub command: Option<ModelsCommand>,
}

#[derive(Debug, Subcommand)]
pub enum ModelsCommand {
    /// Plan deletion, or delete with --apply
    Delete(DeleteArgs),
}

#[derive(Debug, Args)]
pub struct DeleteArgs {
    /// Model files to delete (from cclean models)
    #[arg(value_name = "MODEL")]
    pub models: Vec<String>,

    /// Delete the selected models instead of only planning
    #[arg(long)]
    pub apply: bool,

    /// Skip the interactive confirmation prompt
    #[arg(long)]
    pub yes: bool,

    /// Model to point launchers at when a deleted model is referenced
    #[arg(long, value_name = "MODEL")]
    pub repoint_to: Option<String>,
}

pub fn run(args: &ModelsArgs, json: bool) -> Result<(), CliError> {
    match &args.command {
        None => list(json),
        Some(ModelsCommand::Delete(delete_args)) => delete(delete_args, json),
    }
}

fn list(json: bool) -> Result<(), CliError> {
    let roots = Roots::from_env().map_err(|err| CliError::Failed(err.to_string()))?;
    let active = running_model_paths();
    let report = list_models(&roots, &active);
    print_models_report(&report, json)
}

fn delete(args: &DeleteArgs, json: bool) -> Result<(), CliError> {
    let roots = Roots::from_env().map_err(|err| CliError::Failed(err.to_string()))?;
    let protected = ProtectedPaths::from_env(&roots);
    let active = running_model_paths();
    let report = list_models(&roots, &active);

    let selected = if args.models.is_empty() {
        let stdin_is_terminal = io::stdin().is_terminal();
        if stdin_is_terminal && !json {
            match choose_models(&report)? {
                Some(paths) => paths,
                None => return Ok(()),
            }
        } else {
            return Err(CliError::Usage(
                "no model paths given; pass one or more model paths from cclean models".to_owned(),
            ));
        }
    } else {
        args.models.iter().map(PathBuf::from).collect()
    };
    let repoint_to = args.repoint_to.as_deref().map(PathBuf::from);

    if !args.apply {
        let plan = delete_models(&report, &protected, &selected, repoint_to.as_deref(), false)
            .map_err(model_error)?;
        print_clean_report(&plan, json, true)?;
        return if plan.failed.is_empty() {
            Ok(())
        } else {
            Err(CliError::ReportedFailure)
        };
    }

    let prompt = should_prompt(args.apply, args.yes, json, io::stdin().is_terminal());
    if prompt {
        let plan = delete_models(&report, &protected, &selected, repoint_to.as_deref(), false)
            .map_err(model_error)?;
        print_clean_report(&plan, false, true)?;
        if !confirm_plan(&plan)? {
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "Nothing was deleted.").map_err(write_error)?;
            return Ok(());
        }
    }

    let fresh_active = running_model_paths();
    let fresh_report = list_models(&roots, &fresh_active);
    let result = delete_models(
        &fresh_report,
        &protected,
        &selected,
        repoint_to.as_deref(),
        true,
    )
    .map_err(model_error)?;
    let failed = !result.failed.is_empty();
    print_clean_report(&result, json, false)?;
    if failed {
        Err(CliError::ReportedFailure)
    } else {
        Ok(())
    }
}

fn should_prompt(apply: bool, yes: bool, json: bool, stdin_is_terminal: bool) -> bool {
    apply && !yes && !json && stdin_is_terminal
}

fn choose_models(report: &ModelsReport) -> Result<Option<Vec<PathBuf>>, CliError> {
    let candidates: Vec<&ModelFile> = report.models.iter().filter(|model| !model.active).collect();
    if candidates.is_empty() {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "No models to delete.").map_err(write_error)?;
        return Ok(None);
    }

    {
        let mut stdout = io::stdout().lock();
        for (index, model) in candidates.iter().enumerate() {
            writeln!(
                stdout,
                "{}. {} ({})",
                index + 1,
                model.path.display(),
                human_bytes(model.bytes)
            )
            .map_err(write_error)?;
        }
    }
    {
        let mut stderr = io::stderr().lock();
        write!(
            stderr,
            "Select models to delete (numbers, comma separated; empty cancels): "
        )
        .map_err(write_error)?;
        stderr.flush().map_err(write_error)?;
    }

    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|err| CliError::Failed(format!("could not read selection: {err}")))?;
    if line.trim().is_empty() {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "Nothing was deleted.").map_err(write_error)?;
        return Ok(None);
    }
    let indexes = parse_selection(&line, candidates.len())?;
    if indexes.is_empty() {
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "Nothing was deleted.").map_err(write_error)?;
        return Ok(None);
    }
    Ok(Some(
        indexes
            .into_iter()
            .map(|index| candidates[index].path.clone())
            .collect(),
    ))
}

fn parse_selection(line: &str, count: usize) -> Result<Vec<usize>, CliError> {
    let mut selected = Vec::new();
    for token in line
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|token| !token.is_empty())
    {
        let Ok(number) = token.parse::<usize>() else {
            return Err(CliError::Usage(format!(
                "invalid selection \"{token}\"; enter numbers from 1 to {count}"
            )));
        };
        if number == 0 || number > count {
            return Err(CliError::Usage(format!(
                "selection \"{token}\" is out of range; enter numbers from 1 to {count}"
            )));
        }
        if !selected.contains(&(number - 1)) {
            selected.push(number - 1);
        }
    }
    Ok(selected)
}

fn confirm_plan(report: &ModelCleanReport) -> Result<bool, CliError> {
    let mut stderr = io::stderr().lock();
    write!(
        stderr,
        "Delete {} models ({})? [y/N] ",
        report.models.len(),
        human_bytes(report.total_bytes)
    )
    .map_err(write_error)?;
    stderr.flush().map_err(write_error)?;
    drop(stderr);

    let mut line = String::new();
    io::stdin()
        .read_line(&mut line)
        .map_err(|err| CliError::Failed(format!("could not read answer: {err}")))?;
    let answer = line.trim();
    Ok(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"))
}

fn model_error(err: ModelError) -> CliError {
    CliError::Usage(err.to_string())
}

fn print_models_report(report: &ModelsReport, json: bool) -> Result<(), CliError> {
    if json {
        print_json(report)?;
    } else {
        let text = render_models_text(report);
        let mut stdout = io::stdout().lock();
        write!(stdout, "{text}").map_err(write_error)?;
    }
    Ok(())
}

fn print_clean_report(
    report: &ModelCleanReport,
    json: bool,
    dry_run: bool,
) -> Result<(), CliError> {
    if json {
        print_json(report)?;
    } else {
        let text = render_clean_text(report, dry_run);
        let mut stdout = io::stdout().lock();
        write!(stdout, "{text}").map_err(write_error)?;
    }
    Ok(())
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<(), CliError> {
    let text = serde_json::to_string(value)
        .map_err(|err| CliError::Failed(format!("could not render JSON: {err}")))?;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{text}").map_err(write_error)
}

fn render_models_text(report: &ModelsReport) -> String {
    let mut out = String::new();
    let mut table = Table::new();
    table.load_style(ASCII_FULL);
    table.set_content_arrangement(ContentArrangement::Dynamic);
    table.set_header(vec!["Model", "Size", "Active", "Launchers"]);
    for model in &report.models {
        let launchers = if model.launchers.is_empty() {
            "-".to_owned()
        } else {
            model
                .launchers
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        table.add_row(vec![
            model.path.display().to_string(),
            human_bytes(model.bytes),
            if model.active { "yes" } else { "no" }.to_owned(),
            launchers,
        ]);
    }
    table.set_constraints(vec![
        ColumnConstraint::LowerBoundary(Width::Fixed(MODEL_MIN_WIDTH)),
        ColumnConstraint::LowerBoundary(Width::Fixed(SIZE_MIN_WIDTH)),
        ColumnConstraint::LowerBoundary(Width::Fixed(6)),
        ColumnConstraint::LowerBoundary(Width::Fixed(12)),
    ]);
    out.push_str(&format!("{table}\n"));
    out.push_str(&format!(
        "Total: {}. Nothing was deleted.\n",
        human_bytes(report.total_bytes)
    ));
    out
}

fn render_clean_text(report: &ModelCleanReport, dry_run: bool) -> String {
    let mut out = render_clean_table(report, dry_run);
    if dry_run {
        for update in &report.launcher_updates {
            out.push_str(&format!(
                "Repoint: {} -> {} (backup {})\n",
                update.launcher.display(),
                update.to.display(),
                update.backup.display()
            ));
        }
        for failure in &report.failed {
            out.push_str(&format!(
                "Failed: {}: {}\n",
                failure.path.display(),
                failure.error
            ));
        }
        out.push_str("Dry run: nothing was deleted. Run with --apply to delete.\n");
    } else {
        for update in &report.launcher_updates {
            out.push_str(&format!(
                "Repointed: {} -> {} (backup {})\n",
                update.launcher.display(),
                update.to.display(),
                update.backup.display()
            ));
        }
        if report.failed.is_empty() {
            out.push_str(&format!("Freed: {}.\n", human_bytes(report.freed_bytes)));
        } else {
            out.push_str(&format!(
                "Freed: {}. {} failed:\n",
                human_bytes(report.freed_bytes),
                report.failed.len()
            ));
            for failure in &report.failed {
                out.push_str(&format!(
                    "failed: {}: {}\n",
                    failure.path.display(),
                    failure.error
                ));
            }
        }
    }
    out
}

fn render_clean_table(report: &ModelCleanReport, dry_run: bool) -> String {
    let mut table = Table::new();
    table.load_style(ASCII_FULL);
    table.set_content_arrangement(ContentArrangement::Dynamic);
    if dry_run {
        table.set_header(vec!["Model", "Size"]);
        for model in &report.models {
            table.add_row(vec![
                model.path.display().to_string(),
                human_bytes(model.bytes),
            ]);
        }
        table.set_constraints(vec![
            ColumnConstraint::LowerBoundary(Width::Fixed(MODEL_MIN_WIDTH)),
            ColumnConstraint::LowerBoundary(Width::Fixed(SIZE_MIN_WIDTH)),
        ]);
    } else {
        table.set_header(vec!["Model", "Before", "Freed"]);
        for model in &report.models {
            table.add_row(vec![
                model.path.display().to_string(),
                human_bytes(model.bytes),
                human_bytes(model.freed_bytes),
            ]);
        }
        table.set_constraints(vec![
            ColumnConstraint::LowerBoundary(Width::Fixed(MODEL_MIN_WIDTH)),
            ColumnConstraint::LowerBoundary(Width::Fixed(SIZE_MIN_WIDTH)),
            ColumnConstraint::LowerBoundary(Width::Fixed(SIZE_MIN_WIDTH)),
        ]);
    }
    format!("{table}\n")
}

fn write_error(err: io::Error) -> CliError {
    CliError::Failed(format!("could not write output: {err}"))
}

#[cfg(test)]
mod tests {
    use super::{CliError, parse_selection, should_prompt};

    fn usage_message(result: Result<Vec<usize>, CliError>) -> String {
        match result.unwrap_err() {
            CliError::Usage(message) => message,
            other => panic!("expected usage error, got {other:?}"),
        }
    }

    #[test]
    fn prompts_only_for_interactive_apply_without_yes_or_json() {
        assert!(should_prompt(true, false, false, true));
        assert!(!should_prompt(false, false, false, true));
        assert!(!should_prompt(true, true, false, true));
        assert!(!should_prompt(true, false, true, true));
        assert!(!should_prompt(true, false, false, false));
        assert!(!should_prompt(false, true, true, false));
    }

    #[test]
    fn parses_comma_and_space_separated_selection_and_dedupes() {
        assert_eq!(parse_selection("1, 3 2,1", 3).unwrap(), vec![0, 2, 1]);
        assert_eq!(parse_selection(" 2 ", 2).unwrap(), vec![1]);
        assert!(parse_selection(" ", 3).unwrap().is_empty());
        assert!(parse_selection(",", 3).unwrap().is_empty());
    }

    #[test]
    fn rejects_non_number_and_out_of_range_tokens() {
        let error = usage_message(parse_selection("1, abc", 3));
        assert!(error.contains("abc"), "{error}");
        let error = usage_message(parse_selection("0", 3));
        assert!(error.contains("0"), "{error}");
        let error = usage_message(parse_selection("4", 3));
        assert!(error.contains("4"), "{error}");
    }
}
