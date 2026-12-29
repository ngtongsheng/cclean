use std::fmt;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::state::{PLANS, StateError, StateFolder, unix_ms};
use crate::target::Item;

const VALID_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// What was agreed: the items that `apply` may act on, and until when they were looked at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub plan: String,
    /// Milliseconds since 1970. What changed later is not part of the plan.
    pub made_at_ms: u64,
    /// The run that used this plan. A plan works once.
    pub used_by: Option<String>,
    /// A person said no. Files from before this was known do not have it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub declined: bool,
    pub items: Vec<Item>,
    /// Where launchers of a deleted model are to point, when the caller chose it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repoint_to: Option<PathBuf>,
    /// The run whose settings this plan puts back. Without it the same targets are turned off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub undo_of: Option<String>,
}

/// The fields that change after a person saw the plan. Every other saved field is part of what
/// they agree to.
const NOT_IN_HASH: [&str; 2] = ["used_by", "declined"];

/// Stands for the exact content of one plan. Only `plan_hash` makes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanHash([u8; 32]);

impl fmt::Display for PlanHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

/// The SHA-256 of what is saved of `plan`, without what changes later. An error means that the
/// plan cannot be saved either.
pub fn plan_hash(plan: &Plan) -> Result<PlanHash, StateError> {
    let broken = |err: serde_json::Error| StateError::Broken {
        path: PathBuf::from(&plan.plan),
        detail: err.to_string(),
    };
    let mut saved = serde_json::to_value(plan).map_err(broken)?;
    if let Value::Object(fields) = &mut saved {
        for name in NOT_IN_HASH {
            fields.remove(name);
        }
    }
    let text = serde_json::to_vec(&saved).map_err(broken)?;
    Ok(PlanHash(Sha256::digest(text).into()))
}

impl Plan {
    /// `None` when the saved number is not a possible time.
    pub(crate) fn made_at(&self) -> Option<SystemTime> {
        UNIX_EPOCH.checked_add(Duration::from_millis(self.made_at_ms))
    }

    /// A date in the future comes from a changed clock or an edited file, so it is not valid.
    pub(crate) fn is_valid_at(&self, now: SystemTime) -> bool {
        unix_ms(now)
            .checked_sub(self.made_at_ms)
            .is_some_and(|age| u128::from(age) <= VALID_FOR.as_millis())
    }
}

/// Saves `items` as a new plan and changes nothing else. `made` is the time from just before
/// the scan that found them, the `now` of `find_items`.
pub fn save_plan(
    state: &StateFolder,
    items: Vec<Item>,
    repoint_to: Option<PathBuf>,
    made: SystemTime,
) -> Result<Plan, StateError> {
    state.create(&PLANS, |plan| Plan {
        plan,
        made_at_ms: unix_ms(made),
        used_by: None,
        declined: false,
        items,
        repoint_to,
        undo_of: None,
    })
}

/// The same for the `items` of `find_undo`, which put back what `run` changed.
pub fn save_undo_plan(
    state: &StateFolder,
    items: Vec<Item>,
    run: &str,
    made: SystemTime,
) -> Result<Plan, StateError> {
    state.create(&PLANS, |plan| Plan {
        plan,
        made_at_ms: unix_ms(made),
        used_by: None,
        declined: false,
        items,
        repoint_to: None,
        undo_of: Some(run.to_owned()),
    })
}

pub fn read_plan(state: &StateFolder, id: &str) -> Result<Plan, StateError> {
    let plan: Plan = state.read(&PLANS, id)?;
    // The file name counts, so that a copied plan is marked as used itself.
    Ok(Plan {
        plan: id.to_owned(),
        ..plan
    })
}

pub(crate) fn mark_used(state: &StateFolder, plan: &mut Plan, run: &str) -> Result<(), StateError> {
    plan.used_by = Some(run.to_owned());
    state.write(&PLANS, &plan.plan, plan)
}

pub(crate) fn mark_declined(state: &StateFolder, plan: &mut Plan) -> Result<(), StateError> {
    plan.declined = true;
    state.write(&PLANS, &plan.plan, plan)
}
