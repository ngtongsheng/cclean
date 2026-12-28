use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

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
    pub items: Vec<Item>,
    /// Where launchers of a deleted model are to point, when the caller chose it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repoint_to: Option<PathBuf>,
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
        items,
        repoint_to,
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
