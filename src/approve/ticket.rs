//! What lets a window answer the question about one plan. It guards against an agent that answers
//! by mistake, not against a hostile program of the same user.

use std::fmt;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::apply::{ApplyError, Consent, check_usable};
use crate::plan::{Plan, PlanHash, plan_hash, read_plan};
use crate::state::{StateError, StateFolder, TICKETS, io_error};

/// It goes only to the process of the window.
#[derive(PartialEq, Eq)]
pub struct Ticket(String);

impl Ticket {
    /// For the environment of the window, never for a command line, a log or an error.
    pub fn plain(&self) -> &str {
        &self.0
    }

    fn hash(&self) -> String {
        hex(&Sha256::digest(&self.0))
    }
}

impl From<String> for Ticket {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl fmt::Debug for Ticket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Ticket(..)")
    }
}

/// Stays after the ticket is used up, as the mark that a person was asked about the plan.
#[derive(Serialize, Deserialize)]
struct TicketRecord {
    /// The content of the plan that the ticket was made for.
    plan_hash: String,
    /// `None` once the ticket was used.
    ticket_hash: Option<String>,
}

/// A new ticket for this plan. This is the only time that it can be read. An older one for the
/// same plan no longer fits.
pub fn make_ticket(
    state: &StateFolder,
    plan_id: &str,
    now: SystemTime,
) -> Result<Ticket, ApplyError> {
    let (_, hash) = askable(state, plan_id, now)?;
    let secret =
        random_hex().map_err(|err| io_error(&state.file(&TICKETS, plan_id))(err.into()))?;
    let ticket = Ticket(secret);
    let record = TicketRecord {
        plan_hash: hash.to_string(),
        ticket_hash: Some(ticket.hash()),
    };
    let _lock = state.lock_tickets()?;
    state.write(&TICKETS, plan_id, &record)?;
    Ok(ticket)
}

/// Marks the plan as asked about, without a ticket. A record that fits the plan stays.
pub(super) fn mark_asked(
    state: &StateFolder,
    plan_id: &str,
    now: SystemTime,
) -> Result<(), ApplyError> {
    let (plan, hash) = askable(state, plan_id, now)?;
    let _lock = state.lock_tickets()?;
    if !was_asked(state, &plan)? {
        let record = TicketRecord {
            plan_hash: hash.to_string(),
            ticket_hash: None,
        };
        state.write(&TICKETS, plan_id, &record)?;
    }
    Ok(())
}

/// Makes the ticket useless. `false` when it was used before that.
pub(super) fn revoke_ticket(
    state: &StateFolder,
    plan_id: &str,
    ticket: &Ticket,
) -> Result<bool, StateError> {
    let _lock = state.lock_tickets()?;
    let Some(mut record) = read_record(state, plan_id)? else {
        return Ok(true);
    };
    if record.ticket_hash.is_none() {
        return Ok(false);
    }
    if record.ticket_hash == Some(ticket.hash()) {
        record.ticket_hash = None;
        state.write(&TICKETS, plan_id, &record)?;
    }
    Ok(true)
}

/// The plan and its hash, when a person can still be asked about it.
fn askable(
    state: &StateFolder,
    plan_id: &str,
    now: SystemTime,
) -> Result<(Plan, PlanHash), ApplyError> {
    let plan = read_plan(state, plan_id)?;
    let hash = plan_hash(&plan)?;
    check_usable(&plan, Consent::Person(hash), now)?;
    Ok((plan, hash))
}

/// Uses the ticket up and returns the plan that it was made for. `None` when it does not fit,
/// and then nothing changed.
pub fn take_ticket(
    state: &StateFolder,
    plan_id: &str,
    ticket: &Ticket,
) -> Result<Option<Plan>, StateError> {
    let plan = read_plan(state, plan_id)?;
    let _lock = state.lock_tickets()?;
    let Some(mut record) = read_record(state, plan_id)? else {
        return Ok(None);
    };
    if record.ticket_hash != Some(ticket.hash()) || !is_for(&record, &plan)? {
        return Ok(None);
    }
    record.ticket_hash = None;
    state.write(&TICKETS, plan_id, &record)?;
    Ok(Some(plan))
}

/// Whether a ticket was ever made for the plan as it is now.
pub(super) fn was_asked(state: &StateFolder, plan: &Plan) -> Result<bool, StateError> {
    match read_record(state, &plan.plan) {
        Ok(Some(record)) => is_for(&record, plan),
        // A ticket nobody can read fits nothing. Asking again replaces it.
        Ok(None) | Err(StateError::Broken { .. } | StateError::UnknownVersion { .. }) => Ok(false),
        Err(err) => Err(err),
    }
}

fn read_record(state: &StateFolder, plan_id: &str) -> Result<Option<TicketRecord>, StateError> {
    match state.read(&TICKETS, plan_id) {
        Ok(record) => Ok(Some(record)),
        Err(StateError::NotFound { .. }) => Ok(None),
        Err(err) => Err(err),
    }
}

fn is_for(record: &TicketRecord, plan: &Plan) -> Result<bool, StateError> {
    Ok(record.plan_hash == plan_hash(plan)?.to_string())
}

/// 16 bytes that nobody can guess, as 32 letters and digits.
pub(crate) fn random_hex() -> Result<String, getrandom::Error> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
