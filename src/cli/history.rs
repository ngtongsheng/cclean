use cclean::{history, read_run};
use clap::Args;

use super::CliError;
use super::output::{self, human_bytes};
use super::report;
use super::session::Session;
use super::style::Paint;

#[derive(Debug, Args)]
pub struct HistoryArgs {
    /// Show one run with all its items
    pub run: Option<String>,
}

pub fn run(args: &HistoryArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    if let Some(id) = &args.run {
        let run = read_run(&session.state, id)?;
        if json {
            return output::json(&run);
        }
        return output::line(report::run(&run, paths, Paint::stdout()).trim_end());
    }

    let history = history(&session.state)?;
    if json {
        return output::json(&history);
    }
    if history.runs.is_empty() {
        output::line("No runs yet.")?;
    }
    for run in &history.runs {
        output::line(&format!(
            "{:<6}{:<13}{:>9}   plan {}",
            run.run,
            report::state(run.state),
            human_bytes(run.freed_bytes),
            run.plan
        ))?;
    }
    for path in &history.unreadable {
        output::line(&format!("Could not read: {}", path.display()))?;
    }
    Ok(())
}
