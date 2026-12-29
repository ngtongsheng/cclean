//! Questions from a caller that is no person: the window is opened, the caller hears `asked` at
//! once, and `answer` opens it again.

use std::io::{self, Write};
use std::time::SystemTime;

use cclean::{Item, NotPutBack, Plan, Run, Window, needs_yes, open_window, read_plan};
use clap::Args;
use serde::Serialize;

use super::CliError;
use super::output;
use super::session::Session;
use super::style::Paint;
use super::{apply, prompt, report};

#[derive(Debug, Args)]
pub struct AnswerArgs {
    /// The plan that waits for a yes
    pub plan: String,
}

/// What a caller has to know to tell the owner.
#[derive(Debug, Serialize)]
pub struct Asked {
    pub plan: String,
    state: &'static str,
    /// The run whose settings the plan puts back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undo_of: Option<String>,
    pub items: Vec<Item>,
    /// What an undo leaves out. Only `undo` itself knows it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_put_back: Vec<NotPutBack>,
    pub window: WindowWord,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowWord {
    Opened,
    Busy,
    None,
}

pub fn run(args: &AnswerArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let plan = read_plan(&session.state, &args.plan)?;
    // A used, old or declined plan is refused first, whatever is in it.
    apply::look_at(&session, &plan)?;
    if !asks(&plan) {
        return Err(CliError::Usage(format!(
            "plan {0} needs no yes; `cclean apply {0}` does it",
            plan.plan
        )));
    }
    if prompt::can_ask(json) {
        return apply::in_terminal(&session, &plan.plan, json, paths);
    }
    let asked = ask(&session, plan, paths);
    finish(None, asked, json, paths)
}

/// Prints one document with what ran and what waits, and gives the exit code. A failed item
/// counts before the question. A run is printed also when asking failed, as it happened.
pub fn finish(
    run: Option<&Run>,
    asked: Result<Asked, CliError>,
    json: bool,
    paths: bool,
) -> Result<(), CliError> {
    let (waits, failed) = match asked {
        Ok(asked) => (Some(asked), None),
        Err(err) if run.is_none() => return Err(err),
        Err(err) => (None, Some(err)),
    };
    if json {
        output::json(&Doc {
            run,
            asked: waits.as_ref(),
        })?;
    } else {
        if let Some(run) = run {
            output::line(report::run(run, paths, Paint::stdout()).trim_end())?;
        }
        if let Some(asked) = &waits {
            output::line(&format!(
                "{}{}",
                report::not_put_back(&asked.not_put_back),
                report::asked(&asked.plan, &asked.items, asked.window)
            ))?;
        }
    }
    if let Some(err) = failed {
        let _ = writeln!(io::stderr().lock(), "error: {}", err.message());
        return Err(CliError::ReportedFailure(String::new()));
    }
    run.map_or(Ok(()), apply::outcome_with_reason)?;
    // Only a failed question has no plan that waits, and it returned above.
    Err(CliError::Asked(waits.map_or_else(String::new, |asked| {
        format!("plan {0} waits for a yes: cclean answer {0}", asked.plan)
    })))
}

pub fn asks(plan: &Plan) -> bool {
    plan.items.iter().any(needs_yes)
}

/// Opens the window for `plan`. Why none opened goes to stderr.
pub fn ask(session: &Session, plan: Plan, paths: bool) -> Result<Asked, CliError> {
    let window = open_window(
        &session.state,
        &session.place,
        &session.program,
        &plan.plan,
        paths,
        SystemTime::now(),
    )?;
    let window = match window {
        Window::Opened => WindowWord::Opened,
        Window::Busy => WindowWord::Busy,
        Window::NotOpened { why } => {
            // A note that cannot be written must not hide that the plan waits.
            let _ = writeln!(io::stderr().lock(), "no window: {why}");
            WindowWord::None
        }
    };
    Ok(Asked {
        plan: plan.plan,
        state: "waiting",
        undo_of: plan.undo_of,
        items: plan.items,
        not_put_back: Vec::new(),
        window,
    })
}

#[derive(Serialize)]
struct Doc<'a> {
    #[serde(flatten)]
    run: Option<&'a Run>,
    #[serde(skip_serializing_if = "Option::is_none")]
    asked: Option<&'a Asked>,
}
