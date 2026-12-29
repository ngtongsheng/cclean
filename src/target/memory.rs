//! The programs that use memory as a target. No scan finds them: `memory close` names them.

use std::path::PathBuf;

use super::{Approval, ApprovalRule, Effect, Group, Item, Target};
use crate::memory::AppMemory;

/// Asks running programs to close.
pub const MEMORY: &str = "memory";

const ASKS: &str = "Work that is not saved can make the program ask, or can be lost.";

pub(super) const TARGET: Target = Target {
    id: MEMORY,
    group: Group::Memory,
    title: "Running programs",
    why: "Programs that run now and use memory. They are asked to close and can be started again.",
    effect: Effect::Changes,
    undo: false,
    admin: false,
    hidden: false,
    rule: ApprovalRule::Ask(ASKS),
};

/// The item that closes `app`. Its bytes are memory, not space on a drive.
pub fn memory_item(app: &AppMemory) -> Item {
    Item {
        target: MEMORY.to_owned(),
        path: PathBuf::from(&app.id),
        bytes: app.bytes,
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
        startup: None,
    }
}
