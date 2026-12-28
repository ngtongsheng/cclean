use std::env;
use std::io::{self, Write};
use std::path::PathBuf;

use clap::Args;
use comfy_table::{ColumnConstraint, ContentArrangement, Table, Width, presets::ASCII_FULL};

use cclean::{BigFile, BigReport, find_big_files};

use super::CliError;
use super::output::human_bytes;

const DEFAULT_MIN_SIZE: &str = "100M";
const DEFAULT_LIMIT: usize = 50;
const PATH_MIN_WIDTH: u16 = 24;
const SIZE_MIN_WIDTH: u16 = 10;

#[derive(Debug, Args)]
pub struct BigArgs {
    /// Folders or files to search (default: %USERPROFILE%)
    pub paths: Vec<PathBuf>,

    /// Minimum file size: bytes, or an integer with K, M or G
    #[arg(
        long = "min-size",
        default_value = DEFAULT_MIN_SIZE,
        value_parser = cclean::parse_size
    )]
    pub min_size: u64,

    /// Maximum files to show (0 = no limit)
    #[arg(long, default_value_t = DEFAULT_LIMIT)]
    pub limit: usize,
}

pub fn run(args: &BigArgs, json: bool) -> Result<(), CliError> {
    let roots = resolve_roots(&args.paths)?;
    let report = find_big_files(&roots, args.min_size, args.limit);

    if json {
        let text = serde_json::to_string(&report)
            .map_err(|err| CliError::Failed(format!("could not render JSON: {err}")))?;
        let mut stdout = io::stdout().lock();
        writeln!(stdout, "{text}").map_err(write_error)?;
    } else {
        let text = render_text(&report);
        let mut stdout = io::stdout().lock();
        write!(stdout, "{text}").map_err(write_error)?;
    }
    Ok(())
}

fn resolve_roots(paths: &[PathBuf]) -> Result<Vec<PathBuf>, CliError> {
    if !paths.is_empty() {
        return Ok(paths.to_vec());
    }
    let profile = env::var_os("USERPROFILE").ok_or_else(|| {
        CliError::Failed("environment variable USERPROFILE is not set".to_owned())
    })?;
    Ok(vec![PathBuf::from(profile)])
}

fn write_error(err: io::Error) -> CliError {
    CliError::Failed(format!("could not write output: {err}"))
}

fn render_text(report: &BigReport) -> String {
    let mut out = String::new();
    if report.files.is_empty() {
        out.push_str(&format!(
            "No files at or above {}.\n",
            human_bytes(report.min_bytes)
        ));
        out.push_str("Nothing was deleted.\n");
        return out;
    }

    let noun = if report.total_matches == 1 {
        "match"
    } else {
        "matches"
    };
    out.push_str(&format!(
        "Files at or above {}: {} {noun}",
        human_bytes(report.min_bytes),
        report.total_matches
    ));
    if report.files.len() as u64 != report.total_matches {
        out.push_str(&format!(" (showing {})", report.files.len()));
    }
    out.push('\n');
    out.push_str(&render_table(&report.files));
    out.push_str("Nothing was deleted.\n");
    out
}

fn render_table(files: &[BigFile]) -> String {
    let mut table = Table::new();
    table.load_style(ASCII_FULL);
    table.set_content_arrangement(ContentArrangement::Dynamic);
    table.set_header(vec!["Path", "Size"]);
    for file in files {
        table.add_row(vec![
            file.path.display().to_string(),
            human_bytes(file.bytes),
        ]);
    }
    table.set_constraints(vec![
        ColumnConstraint::LowerBoundary(Width::Fixed(PATH_MIN_WIDTH)),
        ColumnConstraint::LowerBoundary(Width::Fixed(SIZE_MIN_WIDTH)),
    ]);
    format!("{table}\n")
}
