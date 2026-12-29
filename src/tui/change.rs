//! The work behind a review: the text to agree to, and after the yes the change itself, as
//! `src/cli/action.rs` does it for a person.

use std::collections::HashSet;

use cclean::{
    APPS, Consent, Item, ItemResult, Plan, Run, StateError, plan_hash, save_plan, save_undo_plan,
};

use super::jobs::{Answer, Updates};
use super::review::{Chosen, Saved};
use crate::cli::session::Session;
use crate::cli::style::Paint;
use crate::cli::{CliError, action, apply, report};

pub fn prepare(session: &Session, reading: u64, chosen: &Chosen) -> Answer {
    let question = text(session, chosen).map_err(|err| err.message().to_owned());
    Answer::Prepared { reading, question }
}

fn text(session: &Session, chosen: &Chosen) -> Result<String, CliError> {
    let items = &chosen.items;
    match &chosen.undo_of {
        Some(run) => Ok(format!(
            "{}{}",
            report::preview(items, Some(run), None, false, Paint::none()),
            report::not_put_back(&chosen.not_put_back)
        )),
        None => {
            let repoint_to = chosen.repoint_to.as_deref();
            action::preview(session, items, repoint_to, false, Paint::none())
        }
    }
}

/// Only for a person who said yes to the text of `prepare`.
pub fn carry_out(session: &Session, reading: u64, chosen: &Chosen, updates: &Updates) -> Answer {
    let agreed = save(session, chosen).and_then(|plan| {
        // The plan holds the items that were shown, whatever is in its file by now.
        let hash = plan_hash(&plan)?;
        Ok(Saved {
            plan: plan.plan,
            hash,
        })
    });
    run_plan(session, reading, chosen, agreed, updates)
}

/// The same for a plan that waited: it is applied only if its file is still what was shown.
pub fn carry_out_saved(
    session: &Session,
    reading: u64,
    chosen: &Chosen,
    saved: Saved,
    updates: &Updates,
) -> Answer {
    run_plan(session, reading, chosen, Ok(saved), updates)
}

fn run_plan(
    session: &Session,
    reading: u64,
    chosen: &Chosen,
    agreed: Result<Saved, StateError>,
    updates: &Updates,
) -> Answer {
    let mut count = DoneItems::new(&chosen.items);
    let mut started = None;
    let run = agreed.map_err(CliError::from).and_then(|agreed| {
        let consent = Consent::Person(agreed.hash);
        let run = apply::in_session(session, &agreed.plan, consent, |run| {
            started.get_or_insert_with(|| run.run.clone());
            updates.send(Answer::Changing {
                reading,
                done: count.of(run),
                freed_bytes: run.freed_bytes,
            });
        })?;
        Ok(run)
    });
    let is_gone = |run: &Run| {
        let mut items = run.items.iter();
        items.any(|item| item.target == APPS && item.result == ItemResult::Done)
    };
    let removed_app = run.as_ref().is_ok_and(is_gone);
    let text = match (run, started) {
        (Ok(run), _) => report::run(&run, false, Paint::none()),
        (Err(err), None) => format!("Not done: {}\n\nNothing was changed.", err.message()),
        (Err(err), Some(run)) => format!(
            "Run {run} was cut off: {}\n\nA part of it may be done.",
            err.message()
        ),
    };
    Answer::Changed {
        reading,
        text,
        removed_app,
    }
}

fn save(session: &Session, chosen: &Chosen) -> Result<Plan, StateError> {
    let items = chosen.items.clone();
    match &chosen.undo_of {
        Some(run) => save_undo_plan(&session.state, items, run, chosen.made),
        None => {
            let repoint_to = chosen.repoint_to.clone();
            save_plan(&session.state, items, repoint_to, chosen.made)
        }
    }
}

/// Counts the planned items in a run, which also has an entry for each file that stayed.
struct DoneItems<'a> {
    planned: &'a [Item],
    done: HashSet<usize>,
    /// How many entries of the run were looked at.
    looked_at: usize,
}

impl<'a> DoneItems<'a> {
    fn new(planned: &'a [Item]) -> Self {
        Self {
            planned,
            done: HashSet::new(),
            looked_at: 0,
        }
    }

    fn of(&mut self, run: &Run) -> usize {
        for entry in run.items.iter().skip(self.looked_at) {
            let is_entry = |item: &Item| item.target == entry.target && item.path == entry.path;
            self.done.extend(self.planned.iter().position(is_entry));
        }
        self.looked_at = run.items.len();
        self.done.len()
    }
}
