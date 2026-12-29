//! Questions to a person. A question is a plan that waits for a yes; it has no record of its own.

pub(crate) mod launch;
mod test_home;
mod ticket;
mod window;

use std::time::SystemTime;

use crate::apply::ApplyError;
use crate::history::running_run;
use crate::plan::{Plan, mark_declined, read_plan};
use crate::state::{PLANS, StateError, StateFolder};
use crate::target::Approval;

pub use test_home::Place;
pub(crate) use ticket::random_hex;
pub use ticket::{Ticket, make_ticket, take_ticket};
pub use window::{TICKET_VARIABLE, Window, WindowLock, hold_window, open_window};

/// What became of the question about a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionState {
    Waiting,
    /// The plan was used by this run.
    Yes {
        run: String,
    },
    No,
    /// More than 24 hours old, or removed since.
    Expired,
}

/// `None` for a plan that was only saved: nobody was asked about it.
pub fn question_state(
    state: &StateFolder,
    plan_id: &str,
    now: SystemTime,
) -> Result<Option<QuestionState>, StateError> {
    match read_plan(state, plan_id) {
        Ok(plan) => state_of(state, &plan, now),
        Err(StateError::NotFound { .. }) if state.was_made(&PLANS, plan_id)? => {
            Ok(Some(QuestionState::Expired))
        }
        Err(err) => Err(err),
    }
}

/// The plans that wait for an answer, newest first.
pub fn waiting_plans(state: &StateFolder, now: SystemTime) -> Result<Vec<Plan>, StateError> {
    let mut waiting = Vec::new();
    for id in state.newest_first(&PLANS)? {
        let plan = match read_plan(state, &id) {
            Ok(plan) => plan,
            // It was removed just now, or nobody can say yes to it.
            Err(
                StateError::NotFound { .. }
                | StateError::Broken { .. }
                | StateError::UnknownVersion { .. },
            ) => continue,
            Err(err @ StateError::Io { .. }) => return Err(err),
        };
        if state_of(state, &plan, now)? == Some(QuestionState::Waiting) {
            waiting.push(plan);
        }
    }
    Ok(waiting)
}

/// Writes down that a person said no, so that the plan can never be applied. A second no
/// changes nothing.
pub fn decline(state: &StateFolder, plan_id: &str) -> Result<(), ApplyError> {
    let Some(_lock) = state.lock_for_change()? else {
        return Err(ApplyError::Busy {
            run: running_run(state)?,
        });
    };
    let mut plan = read_plan(state, plan_id)?;
    if let Some(run) = plan.used_by {
        return Err(ApplyError::AlreadyUsed {
            plan: plan.plan,
            run,
        });
    }
    if !plan.declined {
        mark_declined(state, &mut plan)?;
    }
    Ok(())
}

fn state_of(
    state: &StateFolder,
    plan: &Plan,
    now: SystemTime,
) -> Result<Option<QuestionState>, StateError> {
    if let Some(run) = &plan.used_by {
        return Ok(Some(QuestionState::Yes { run: run.clone() }));
    }
    if plan.declined {
        return Ok(Some(QuestionState::No));
    }
    if !plan.is_valid_at(now) {
        return Ok(Some(QuestionState::Expired));
    }
    let asks = plan.items.iter().any(|i| i.approval != Approval::Free);
    let waits = asks && ticket::was_asked(state, plan)?;
    Ok(waits.then_some(QuestionState::Waiting))
}
