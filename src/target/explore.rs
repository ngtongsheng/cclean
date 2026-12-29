//! What a person picks in a folder as a target. No scan finds it: `explore delete` names it.

use std::path::PathBuf;

use super::{Approval, ApprovalRule, Effect, Group, Item, Target};

/// Moves named files and folders to the Recycle Bin.
pub const EXPLORE: &str = "explore";

const ASKS: &str = "It goes to the Recycle Bin.";

pub(super) const TARGET: Target = Target {
    id: EXPLORE,
    group: Group::Explore,
    title: "Named files and folders",
    why: "Files and folders that you name. They go to the Recycle Bin, where Windows can restore them.",
    effect: Effect::Changes,
    undo: false,
    admin: false,
    hidden: false,
    rule: ApprovalRule::Ask(ASKS),
};

/// The item that moves `path`, which has `bytes` in it.
pub(crate) fn explore_item(path: PathBuf, bytes: u64) -> Item {
    Item {
        target: EXPLORE.to_owned(),
        path,
        bytes,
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
