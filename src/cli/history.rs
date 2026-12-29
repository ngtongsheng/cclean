use std::time::SystemTime;

use cclean::{
    History, Item, QuestionState, StateError, history, question_state, read_plan, read_run,
    waiting_plans,
};
use clap::Args;
use serde::Serialize;

use super::CliError;
use super::output::{self, human_bytes};
use super::report;
use super::session::Session;
use super::style::Paint;

#[derive(Debug, Args)]
pub struct HistoryArgs {
    /// A run with all its items, or a plan (p3) for what became of its question
    #[arg(value_name = "RUN|PLAN")]
    pub run: Option<String>,
}

/// What became of the question about one plan.
#[derive(Serialize)]
struct Question {
    plan: String,
    state: &'static str,
    /// The run whose settings the plan puts back.
    #[serde(skip_serializing_if = "Option::is_none")]
    undo_of: Option<String>,
    /// Empty when the plan is gone.
    items: Vec<Item>,
    run: Option<String>,
}

#[derive(Serialize)]
struct Doc<'a> {
    #[serde(flatten)]
    history: &'a History,
    waiting: &'a [Question],
}

pub fn run(args: &HistoryArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    if let Some(id) = &args.run {
        if id.starts_with('p') {
            return one_question(&session, id, json, paths);
        }
        let run = read_run(&session.state, id)?;
        if json {
            return output::json(&run);
        }
        return output::line(report::run(&run, paths, Paint::stdout()).trim_end());
    }

    let history = history(&session.state)?;
    let waiting: Vec<Question> = waiting_plans(&session.state, SystemTime::now())?
        .into_iter()
        .map(|plan| Question {
            plan: plan.plan,
            state: word(&QuestionState::Waiting),
            undo_of: plan.undo_of,
            items: plan.items,
            run: None,
        })
        .collect();
    if json {
        return output::json(&Doc {
            history: &history,
            waiting: &waiting,
        });
    }
    for question in &waiting {
        output::line(&format!(
            "{:<6}waits for a yes: {}. `cclean answer {}` asks again.",
            question.plan,
            report::amount(&question.items),
            question.plan
        ))?;
    }
    if history.runs.is_empty() {
        output::line("No runs yet.")?;
    }
    for run in &history.runs {
        let freed = if report::is_about_space(run) {
            human_bytes(run.freed_bytes)
        } else {
            String::new()
        };
        output::line(&format!(
            "{:<6}{:<13}{:>9}   plan {}",
            run.run,
            report::state(run.state),
            freed,
            run.plan
        ))?;
    }
    for path in &history.unreadable {
        output::line(&format!("Could not read: {}", path.display()))?;
    }
    Ok(())
}

fn one_question(session: &Session, id: &str, json: bool, paths: bool) -> Result<(), CliError> {
    let Some(state) = question_state(&session.state, id, SystemTime::now())? else {
        return Err(CliError::Usage(format!(
            "nobody was asked about plan {id}; `cclean apply {id}` does it"
        )));
    };
    let (undo_of, items) = match read_plan(&session.state, id) {
        Ok(plan) => (plan.undo_of, plan.items),
        Err(StateError::NotFound { .. }) => (None, Vec::new()),
        Err(err) => return Err(err.into()),
    };
    let question = Question {
        plan: id.to_owned(),
        state: word(&state),
        undo_of,
        items,
        run: match state {
            QuestionState::Yes { run } => Some(run),
            QuestionState::Waiting | QuestionState::No | QuestionState::Expired => None,
        },
    };
    if json {
        return output::json(&question);
    }
    if !question.items.is_empty() {
        let text = report::preview(
            &question.items,
            question.undo_of.as_deref(),
            None,
            paths,
            Paint::stdout(),
        );
        output::line(text.trim_end())?;
    }
    let answer = match (&question.run, question.state) {
        (Some(run), _) => format!("yes, done by run {run}. `cclean history {run}` shows it."),
        (None, "waiting") => format!("waits for a yes. `cclean answer {id}` asks again."),
        (None, "no") => "the owner said no. Nothing was changed.".to_owned(),
        (None, _) => "expired without an answer. Make a new plan.".to_owned(),
    };
    output::line(&format!("Plan {id}: {answer}"))
}

fn word(state: &QuestionState) -> &'static str {
    match state {
        QuestionState::Waiting => "waiting",
        QuestionState::Yes { .. } => "yes",
        QuestionState::No => "no",
        QuestionState::Expired => "expired",
    }
}
