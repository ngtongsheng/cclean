use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cclean::{Approval, Consent, Item, plan_hash, preview_models, save_plan};
use clap::Args;

use super::CliError;
use super::selection::Selection;
use super::session::Session;
use super::style::Paint;
use super::{answer, apply, output, prompt, report, selection};

#[derive(Debug, Default, Args)]
pub struct CleanArgs {
    /// Targets from cclean list (default: everything that is free)
    #[arg(value_name = "TARGET")]
    pub targets: Vec<String>,

    /// A model for ai-models, a folder for leftovers or a file for old-installers, as cclean check
    /// lists it (repeatable); without it all old installers are taken
    #[arg(long, value_name = "PATH")]
    pub item: Vec<PathBuf>,

    /// Model to point launchers at when a deleted model is named in them
    #[arg(long, value_name = "PATH")]
    pub repoint_to: Option<PathBuf>,
}

/// `clean`, and `run` when no target is named.
pub fn run(args: &CleanArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let made = SystemTime::now();
    let selection = selection::items(args, &session, made, json)?;
    carry_out(&session, selection, made, json, paths)
}

/// Asks what has to be asked and does the rest. `made` is the time from before the selection.
pub fn carry_out(
    session: &Session,
    selection: Selection,
    made: SystemTime,
    json: bool,
    paths: bool,
) -> Result<(), CliError> {
    if !prompt::can_ask(json) {
        return without_person(session, selection, made, json, paths);
    }
    if selection.items.is_empty() {
        return output::line("Nothing to clean.");
    }
    let repoint_to = selection.repoint_to.as_deref();
    let text = preview(
        session,
        &selection.items,
        repoint_to,
        paths,
        Paint::stderr(),
    )?;
    if !prompt::confirm(&text)? {
        return output::line("Nothing was changed.");
    }
    let plan = save_plan(&session.state, selection.items, selection.repoint_to, made)?;
    // The plan holds the items that were shown, whatever is in its file by now.
    let consent = Consent::Person(plan_hash(&plan)?);
    apply::execute(session, &plan.plan, consent, json, paths)
}

/// What a person reads before they say yes to `items`, here and in the app.
pub fn preview(
    session: &Session,
    items: &[Item],
    repoint_to: Option<&Path>,
    paths: bool,
    paint: Paint,
) -> Result<String, CliError> {
    let models = preview_models(&session.roots, &session.protected, items, repoint_to)
        .map_err(|err| CliError::Usage(err.to_string()))?;
    Ok(report::preview(items, None, models.as_ref(), paths, paint))
}

/// Free items are done at once. Those that need a yes go into a plan of their own, which waits.
fn without_person(
    session: &Session,
    selection: Selection,
    made: SystemTime,
    json: bool,
    paths: bool,
) -> Result<(), CliError> {
    let (free, asks): (Vec<Item>, Vec<Item>) = selection
        .items
        .into_iter()
        .partition(|item| item.approval == Approval::Free);
    if asks.is_empty() {
        let plan = save_plan(&session.state, free, selection.repoint_to, made)?;
        return apply::execute(session, &plan.plan, Consent::FreeOnly, json, paths);
    }
    // Every model needs a yes, so what to point launchers at goes with the plan that waits.
    let run = if free.is_empty() {
        None
    } else {
        let plan = save_plan(&session.state, free, None, made)?;
        Some(apply::with_progress(
            session,
            &plan.plan,
            Consent::FreeOnly,
            json,
        )?)
    };
    let asked = save_plan(&session.state, asks, selection.repoint_to, made)
        .map_err(CliError::from)
        .and_then(|plan| answer::ask(session, plan, paths));
    answer::finish(run.as_ref(), asked, json, paths)
}
