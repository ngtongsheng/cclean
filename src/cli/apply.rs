use std::time::SystemTime;

use cclean::{Consent, RunState, apply, check_usable, preview_models, read_plan};
use clap::Args;

use super::CliError;
use super::output::{self, human_bytes};
use super::progress::ProgressLine;
use super::session::Session;
use super::style::Paint;
use super::{prompt, report};

#[derive(Debug, Args)]
pub struct ApplyArgs {
    /// A plan from cclean plan
    pub plan: String,
}

pub fn run(args: &ApplyArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let consent = if prompt::can_ask(json) {
        let plan = read_plan(&session.state, &args.plan)?;
        // A used or old plan is refused before anybody is asked about it.
        check_usable(&plan, Consent::Person, SystemTime::now())?;
        // A choice that no longer fits shows as failed items in the run.
        let preview = preview_models(
            &session.roots,
            &session.protected,
            &plan.items,
            plan.repoint_to.as_deref(),
        )
        .ok()
        .flatten();
        let text = report::preview(&plan.items, preview.as_ref(), paths, Paint::stderr());
        if !prompt::confirm(&text)? {
            return output::line("Nothing was changed.");
        }
        Consent::Person
    } else {
        Consent::FreeOnly
    };
    execute(&session, &args.plan, consent, json, paths)
}

/// Applies a saved plan and prints the run. A failed item is exit 1 with the report on stdout.
pub fn execute(
    session: &Session,
    plan: &str,
    consent: Consent,
    json: bool,
    paths: bool,
) -> Result<(), CliError> {
    let run = {
        let mut line = ProgressLine::new(json);
        apply(
            &session.state,
            &session.roots,
            &session.protected,
            plan,
            consent,
            SystemTime::now(),
            |run| {
                line.show(&format!("Cleaning: {} freed", human_bytes(run.freed_bytes)));
            },
        )?
    };
    if json {
        output::json(&run)?;
    } else {
        output::line(report::run(&run, paths, Paint::stdout()).trim_end())?;
    }
    match run.state {
        RunState::Partial | RunState::Failed => Err(CliError::ReportedFailure),
        RunState::Running | RunState::Done | RunState::Interrupted => Ok(()),
    }
}
