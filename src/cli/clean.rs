use std::io::{self, IsTerminal, Write};

use clap::Args;
use comfy_table::{Table, presets::ASCII_FULL};

use cclean::{CATEGORIES, CleanReport, Kind, ProtectedPaths, Roots, clean};

use super::CliError;
use super::scan::human_bytes;

#[derive(Debug, Args)]
pub struct CleanArgs {
    /// Category ids to clean (default: the five safe categories)
    #[arg(value_name = "CATEGORY")]
    pub categories: Vec<String>,

    /// Delete the selected categories instead of only planning
    #[arg(long)]
    pub apply: bool,

    /// Skip the interactive confirmation prompt
    #[arg(long)]
    pub yes: bool,
}

pub fn run(args: &CleanArgs, json: bool) -> Result<(), CliError> {
    let selected = select(&args.categories)?;
    let ids: Vec<&str> = selected.iter().map(String::as_str).collect();
    let roots = Roots::from_env().map_err(|err| CliError::Failed(err.to_string()))?;
    let protected = ProtectedPaths::from_env(&roots);

    if !args.apply {
        let mut report = clean(&roots, &protected, &ids, false).map_err(clean_error)?;
        sort_categories(&mut report);
        return print_report(&report, json, true);
    }

    let prompt = should_prompt(args.apply, args.yes, json, io::stdin().is_terminal());
    if prompt {
        let mut plan = clean(&roots, &protected, &ids, false).map_err(clean_error)?;
        sort_categories(&mut plan);
        print_report(&plan, false, true)?;
        if !confirm_plan(&plan)? {
            let mut stdout = io::stdout().lock();
            writeln!(stdout, "Nothing was deleted.").map_err(write_error)?;
            return Ok(());
        }
    }

    let mut report = clean(&roots, &protected, &ids, true).map_err(clean_error)?;
    sort_categories(&mut report);
    let failed = !report.failed.is_empty();
    print_report(&report, json, false)?;
    if failed {
        Err(CliError::ReportedFailure)
    } else {
        Ok(())
    }
}

fn should_prompt(apply: bool, yes: bool, json: bool, stdin_is_terminal: bool) -> bool {
    apply && !yes && !json && stdin_is_terminal
}

fn select(requested: &[String]) -> Result<Vec<String>, CliError> {
    if requested.is_empty() {
        return Ok(CATEGORIES
            .iter()
            .filter(|category| category.kind == Kind::Safe)
            .map(|category| category.id.to_owned())
            .collect());
    }
    let mut selected = Vec::new();
    for id in requested {
        if !CATEGORIES.iter().any(|category| category.id == id) {
            let valid: Vec<&str> = CATEGORIES.iter().map(|category| category.id).collect();
            return Err(CliError::Usage(format!(
                "unknown category \"{id}\"; valid categories: {}",
                valid.join(", ")
            )));
        }
        if !selected.contains(id) {
            selected.push(id.clone());
        }
    }
    Ok(selected)
}

fn clean_error(err: cclean::UnknownCategory) -> CliError {
    CliError::Usage(err.to_string())
}

fn confirm_plan(report: &CleanReport) -> Result<bool, CliError> {
    let noun = if report.categories.len() == 1 {
        "category"
    } else {
        "categories"
    };
    let mut stderr = io::stderr().lock();
    write!(
        stderr,
        "Delete these {} {noun} ({})? [y/N] ",
        report.categories.len(),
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

fn print_report(report: &CleanReport, json: bool, dry_run: bool) -> Result<(), CliError> {
    if json {
        let text = serde_json::to_string(report)
            .map_err(|err| CliError::Failed(format!("could not render JSON: {err}")))?;
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "{text}").map_err(write_error)?;
    } else {
        let text = render_text(report, dry_run);
        let mut stdout = io::stdout().lock();
        write!(stdout, "{text}").map_err(write_error)?;
    }
    Ok(())
}

fn sort_categories(report: &mut CleanReport) {
    report.categories.sort_by(|a, b| {
        kind_rank(a.kind)
            .cmp(&kind_rank(b.kind))
            .then_with(|| b.bytes.cmp(&a.bytes))
            .then_with(|| a.id.cmp(b.id))
    });
}

fn kind_rank(kind: Kind) -> u8 {
    match kind {
        Kind::Safe => 0,
        Kind::Ask => 1,
        Kind::Dev => 2,
    }
}

fn render_text(report: &CleanReport, dry_run: bool) -> String {
    let mut out = render_table(report, dry_run);
    if dry_run {
        for failure in &report.failed {
            out.push_str(&format!(
                "Failed: {}: {}\n",
                failure.path.display(),
                failure.error
            ));
        }
        out.push_str("Dry run: nothing was deleted. Run with --apply to delete.\n");
    } else if report.failed.is_empty() {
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
    out
}

fn render_table(report: &CleanReport, dry_run: bool) -> String {
    let mut table = Table::new();
    table.load_style(ASCII_FULL);
    if dry_run {
        table.set_header(vec!["Category", "Size"]);
        for category in &report.categories {
            table.add_row(vec![category.title.to_owned(), human_bytes(category.bytes)]);
        }
    } else {
        table.set_header(vec!["Category", "Before", "Freed"]);
        for category in &report.categories {
            table.add_row(vec![
                category.title.to_owned(),
                human_bytes(category.bytes),
                human_bytes(category.freed_bytes),
            ]);
        }
    }
    format!("{table}\n")
}

fn write_error(err: io::Error) -> CliError {
    CliError::Failed(format!("could not write output: {err}"))
}

#[cfg(test)]
mod tests {
    use super::should_prompt;

    #[test]
    fn prompts_only_for_interactive_apply_without_yes_or_json() {
        assert!(should_prompt(true, false, false, true));
        assert!(!should_prompt(false, false, false, true));
        assert!(!should_prompt(true, true, false, true));
        assert!(!should_prompt(true, false, true, true));
        assert!(!should_prompt(true, false, false, false));
        assert!(!should_prompt(false, true, true, false));
    }
}
