//! What starts at sign-in as targets. No scan finds the entries: `startup` lists them.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{Approval, ApprovalRule, Effect, Group, Item, Target};
use crate::startup::{StartupEntry, StartupState};

/// The entries of the user.
pub const STARTUP: &str = "startup";
/// The entries of the PC and the scheduled tasks.
pub const STARTUP_PC: &str = "startup-pc";

const ASKS: &str = "It changes what starts when you sign in.";

pub(super) const TARGETS: [Target; 2] = [
    Target {
        id: STARTUP,
        group: Group::Startup,
        title: "Startup entries",
        why: "Programs that start by themselves when you sign in. Turning one off deletes nothing.",
        effect: Effect::Changes,
        undo: true,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Ask(ASKS),
    },
    Target {
        id: STARTUP_PC,
        group: Group::Startup,
        title: "Startup entries of the PC",
        why: "Programs and tasks of the whole PC that start by themselves at sign-in. Turning one \
              off deletes nothing.",
        effect: Effect::Changes,
        undo: true,
        admin: true,
        hidden: false,
        rule: ApprovalRule::Ask(ASKS),
    },
];

/// The entry that an item switches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedStartup {
    pub id: String,
    /// Stands for what the entry starts, as it was found.
    pub digest: String,
    pub from: StartupState,
    pub to: StartupState,
}

/// The item that switches `entry` to `to`.
pub fn startup_item(entry: &StartupEntry, to: StartupState) -> Item {
    let target = if entry.admin { STARTUP_PC } else { STARTUP };
    Item {
        target: target.to_owned(),
        path: PathBuf::from(&entry.name),
        bytes: 0,
        newest: None,
        unlisted: false,
        approval: Approval::Ask {
            reason: ASKS.to_owned(),
        },
        model: None,
        app: None,
        autostart: None,
        change: Vec::new(),
        package: None,
        startup: Some(PlannedStartup {
            id: entry.id.clone(),
            digest: entry.digest.clone(),
            from: entry.state,
            to,
        }),
    }
}

/// Whether `id` names one of the two startup targets.
pub fn is_startup(id: &str) -> bool {
    [STARTUP, STARTUP_PC].contains(&id)
}
