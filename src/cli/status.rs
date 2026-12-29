//! `status`: how the PC is doing, and which command helps. Changes nothing.

use std::io::{self, Write};

use cclean::{Health, Kind, Status, read_status};

use super::CliError;
use super::output::{self, human_bytes};
use super::session::Session;
use super::style::Paint;
use super::wrap::one_line;

/// The longest line of the text.
const WIDTH: usize = 80;
/// The width of the names in front of the parts.
const NAMES: usize = 15;

pub fn run(json: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let status = read_status(&session.roots, &session.place);
    for why in &status.unread {
        let _ = writeln!(io::stderr().lock(), "not read: {}", one_line(why));
    }
    if json {
        return output::json(&status);
    }
    output::line(text(&status, Paint::stdout()).trim_end())
}

/// One line for each part, then the findings.
pub fn text(status: &Status, paint: Paint) -> String {
    let parts = &status.parts;
    let drives = parts.drives.as_ref().map(|drives| {
        drives
            .iter()
            .map(|drive| {
                format!(
                    "{} {} free of {}",
                    drive.label(),
                    human_bytes(drive.available_bytes),
                    human_bytes(drive.total_bytes)
                )
            })
            .collect()
    });
    let disks = parts.disks.as_ref().map(|disks| {
        disks
            .iter()
            .map(|disk| {
                let kind = match disk.kind {
                    Kind::Ssd => " SSD",
                    Kind::Hdd => " HDD",
                    Kind::Unknown => "",
                };
                let health = match disk.health {
                    Health::Healthy => "healthy",
                    Health::Warning => "warning",
                    Health::Unhealthy => "unhealthy",
                    Health::Unknown => "health unknown",
                };
                // Short, so that two disks fit on the line.
                let name: String = disk.name.chars().take(22).collect();
                format!("{name}{kind} {health}")
            })
            .collect()
    });
    let single = |value: Option<String>| value.map(|value| vec![value]);
    let lines = [
        ("Drives", drives),
        ("Disks", disks),
        (
            "Memory",
            single(parts.memory.map(|memory| {
                format!(
                    "{} free of {}",
                    human_bytes(memory.available_bytes),
                    human_bytes(memory.total_bytes)
                )
            })),
        ),
        (
            "Startup",
            single(
                parts
                    .startup
                    .map(|startup| format!("{} on, {} off", startup.on, startup.off)),
            ),
        ),
        (
            "Restart",
            single(parts.restart_pending.map(|pending| {
                let word = if pending { "pending" } else { "none pending" };
                word.to_owned()
            })),
        ),
        ("Power plan", single(parts.power_plan.clone())),
        (
            "Free to clean",
            single(parts.free_to_clean_bytes.map(human_bytes)),
        ),
    ];
    let mut text = String::new();
    for (name, values) in lines {
        let values = values.unwrap_or_else(|| vec!["unknown".to_owned()]);
        text.push_str(&format!("{name:<NAMES$}{}\n", fit(&values, WIDTH - NAMES)));
    }
    text.push('\n');
    if status.findings.is_empty() {
        text.push_str("Nothing needs attention.\n");
        return text;
    }
    text.push_str(&format!("{}\n", paint.heading("Needs attention")));
    for finding in &status.findings {
        let command = finding
            .command
            .map_or_else(String::new, |command| format!(" ({command})"));
        text.push_str(&format!("  {}{command}\n", one_line(&finding.text)));
    }
    text
}

/// As many of `values` as fit in `width` letters, and how many more there are.
fn fit(values: &[String], width: usize) -> String {
    let values: Vec<String> = values.iter().map(|value| one_line(value)).collect();
    for shown in (1..=values.len()).rev() {
        let mut line = values[..shown].join(", ");
        if shown < values.len() {
            line.push_str(&format!(" and {} more", values.len() - shown));
        }
        if line.chars().count() <= width || shown == 1 {
            return line.chars().take(width).collect();
        }
    }
    "none".to_owned()
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn what_does_not_fit_is_counted() {
        let values = ["aaaa", "bbbb", "cccc"].map(str::to_owned);
        assert_eq!(fit(&values, 80), "aaaa, bbbb, cccc");
        assert_eq!(fit(&values, 15), "aaaa and 2 more");
        assert_eq!(fit(&[], 80), "none");
    }
}
