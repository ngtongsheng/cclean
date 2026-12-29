use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::{ApprovalRule, Target};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const FREE_AFTER_DAYS: u32 = 7;
const NEEDS_ADMIN: &str = "It needs admin rights.";

/// Whether an item may be acted on without the owner's yes. In JSON this is two fields:
/// `approval` (`free` or `ask`) and `reason` (null when free).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "ApprovalFields", try_from = "ApprovalFields")]
pub enum Approval {
    Free,
    Ask { reason: String },
}

#[derive(Serialize, Deserialize)]
struct ApprovalFields {
    approval: ApprovalWord,
    reason: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ApprovalWord {
    Free,
    Ask,
}

impl From<Approval> for ApprovalFields {
    fn from(approval: Approval) -> Self {
        match approval {
            Approval::Free => Self {
                approval: ApprovalWord::Free,
                reason: None,
            },
            Approval::Ask { reason } => Self {
                approval: ApprovalWord::Ask,
                reason: Some(reason),
            },
        }
    }
}

impl TryFrom<ApprovalFields> for Approval {
    type Error = &'static str;

    fn try_from(fields: ApprovalFields) -> Result<Self, Self::Error> {
        match (fields.approval, fields.reason) {
            (ApprovalWord::Free, None) => Ok(Self::Free),
            (ApprovalWord::Ask, Some(reason)) => Ok(Self::Ask { reason }),
            (ApprovalWord::Free, Some(_)) => Err("a free item has no reason"),
            (ApprovalWord::Ask, None) => Err("an ask item needs a reason"),
        }
    }
}

/// Decides for one item of `target`. `newest` is the time of its newest file, or `None` when
/// that is unknown.
pub fn approval(target: &Target, newest: Option<SystemTime>, now: SystemTime) -> Approval {
    match target.rule {
        ApprovalRule::Ask(reason) => ask(reason),
        _ if target.admin => ask(NEEDS_ADMIN),
        ApprovalRule::Free => Approval::Free,
        ApprovalRule::FreeWhenOld => approval_by_age(newest, now),
    }
}

fn approval_by_age(newest: Option<SystemTime>, now: SystemTime) -> Approval {
    let Some(newest) = newest else {
        return ask("The age of the newest file is unknown.");
    };
    let Ok(age) = now.duration_since(newest) else {
        return ask("The newest file has a date in the future, so its age is unknown.");
    };
    if age >= DAY * FREE_AFTER_DAYS {
        return Approval::Free;
    }
    let age = match age.as_secs() / DAY.as_secs() {
        0 => "less than 1 day".to_owned(),
        1 => "1 day".to_owned(),
        days => format!("{days} days"),
    };
    ask(format!(
        "The newest file is {age} old; this is free to clean from {FREE_AFTER_DAYS} days."
    ))
}

fn ask(reason: impl Into<String>) -> Approval {
    Approval::Ask {
        reason: reason.into(),
    }
}
