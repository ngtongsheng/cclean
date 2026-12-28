use std::io::{self, Write};

use comfy_table::{Table, presets::ASCII_FULL};

use cclean::{CategorySize, Kind, Roots, ScanReport, scan};

use super::CliError;

const KIB: f64 = 1024.0;

pub fn run(json: bool) -> Result<(), CliError> {
    let roots = Roots::from_env().map_err(|err| CliError::Failed(err.to_string()))?;
    let report = sorted(scan(&roots));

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

fn write_error(err: io::Error) -> CliError {
    CliError::Failed(format!("could not write output: {err}"))
}

fn sorted(mut report: ScanReport) -> ScanReport {
    report.categories.sort_by(|a, b| {
        kind_rank(a.kind)
            .cmp(&kind_rank(b.kind))
            .then_with(|| b.bytes.cmp(&a.bytes))
    });
    report
}

fn kind_rank(kind: Kind) -> u8 {
    match kind {
        Kind::Safe => 0,
        Kind::Ask => 1,
        Kind::Dev => 2,
    }
}

const SECTIONS: [(Kind, &str); 3] = [
    (Kind::Safe, "Safe"),
    (Kind::Ask, "Ask first"),
    (Kind::Dev, "Dev build caches"),
];

pub fn render_text(report: &ScanReport) -> String {
    let mut out = String::new();
    for (kind, heading) in SECTIONS {
        let categories: Vec<&CategorySize> = report
            .categories
            .iter()
            .filter(|category| category.kind == kind)
            .collect();
        out.push_str(heading);
        out.push('\n');
        out.push_str(&render_table(&categories));
        let mut paths = Vec::new();
        for category in &categories {
            for path in &category.paths {
                paths.push((category.id, path));
            }
        }
        if !paths.is_empty() {
            out.push_str("Paths:\n");
            for (id, path) in paths {
                out.push_str(&format!("  {id}: {}\n", path.display()));
            }
        }
        out.push('\n');
    }
    out.push_str(&format!(
        "Total: {}\nNothing was deleted.\n",
        human_bytes(report.total_bytes)
    ));
    out
}

fn render_table(categories: &[&CategorySize]) -> String {
    let mut table = Table::new();
    table.load_style(ASCII_FULL);
    table.set_header(vec!["Category", "Size"]);
    for category in categories {
        table.add_row(vec![category.title.to_owned(), human_bytes(category.bytes)]);
    }
    format!("{table}\n")
}

pub fn human_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut value = bytes as f64 / KIB;
    let mut unit = units[0];
    for next in &units[1..] {
        if value < 1024.0 {
            break;
        }
        value /= KIB;
        unit = next;
    }
    format!("{value:.1} {unit}")
}
