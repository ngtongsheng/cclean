use cclean::{history, read_run};
use clap::Args;

use super::CliError;
use super::output::{self, human_bytes};
use super::report;
use super::session::Session;

#[derive(Debug, Args)]
pub struct HistoryArgs {
    /// Show one run with all its items
    pub run: Option<String>,
}

pub fn run(args: &HistoryArgs, json: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    if let Some(id) = &args.run {
        let run = read_run(&session.state, id)?;
        if json {
            return output::json(&run);
        }
        return output::line(report::run(&run).trim_end());
    }

    let history = history(&session.state)?;
    if json {
        return output::json(&history);
    }
    if history.runs.is_empty() {
        output::line("No runs yet.")?;
    } else {
        let mut table = report::table(&["Run", "Plan", "State", "Freed"]);
        for run in &history.runs {
            table.add_row(vec![
                run.run.clone(),
                run.plan.clone(),
                report::state(run.state).to_owned(),
                human_bytes(run.freed_bytes),
            ]);
        }
        output::line(&table.to_string())?;
    }
    for path in &history.unreadable {
        output::line(&format!("Could not read: {}", path.display()))?;
    }
    Ok(())
}
