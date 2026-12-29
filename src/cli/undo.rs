//! `undo <run>`: puts back the settings, Store apps and autostart entries that a run changed, always
//! after a yes. `plan undo` only saves the plan for it.

use std::time::SystemTime;

use cclean::{Consent, NotPutBack, Plan, Undo, UndoError, find_undo, plan_hash, save_undo_plan};
use clap::Args;
use serde::Serialize;

use super::CliError;
use super::session::Session;
use super::style::Paint;
use super::wrap::one_line;
use super::{answer, apply, output, plan, prompt, report};

#[derive(Debug, Args)]
pub struct UndoArgs {
    /// A run from cclean history
    pub run: String,
}

/// The plan, and what it leaves out.
#[derive(Serialize)]
struct Doc<'a> {
    #[serde(flatten)]
    plan: &'a Plan,
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    not_put_back: &'a [NotPutBack],
}

impl From<UndoError> for CliError {
    fn from(err: UndoError) -> Self {
        match err {
            UndoError::State(err) => err.into(),
            // The text can have a target from the file of the run.
            _ => Self::Usage(one_line(&err.to_string())),
        }
    }
}

fn find(session: &Session, args: &UndoArgs) -> Result<Undo, UndoError> {
    find_undo(&session.state, &session.roots, &session.place, &args.run)
}

pub fn run(args: &UndoArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let made = SystemTime::now();
    let undo = find(&session, args)?;
    if !prompt::can_ask(json) {
        let plan = save_undo_plan(&session.state, undo.items, &args.run, made)?;
        let asked = answer::ask(&session, plan, paths).map(|mut asked| {
            asked.not_put_back = undo.left;
            asked
        });
        return answer::finish(None, asked, json, paths);
    }
    if !prompt::confirm(&preview(&undo, &args.run, paths, Paint::stderr()))? {
        return output::line("Nothing was changed.");
    }
    let plan = save_undo_plan(&session.state, undo.items, &args.run, made)?;
    // The plan holds the items that were shown, whatever is in its file by now.
    let consent = Consent::Person(plan_hash(&plan)?);
    apply::execute(&session, &plan.plan, consent, json, paths)
}

/// `plan undo`.
pub fn save(
    args: &UndoArgs,
    session: &Session,
    made: SystemTime,
    json: bool,
    paths: bool,
) -> Result<(), CliError> {
    let undo = find(session, args)?;
    let text = preview(&undo, &args.run, paths, Paint::stdout());
    let saved = save_undo_plan(&session.state, undo.items, &args.run, made)?;
    if json {
        return output::json(&Doc {
            plan: &saved,
            not_put_back: &undo.left,
        });
    }
    output::line(&format!("{text}{}", plan::is_saved(&saved)))
}

fn preview(undo: &Undo, run: &str, paths: bool, paint: Paint) -> String {
    format!(
        "{}{}",
        report::preview(&undo.items, Some(run), None, paths, paint),
        report::not_put_back(&undo.left)
    )
}
