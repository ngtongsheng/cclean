//! Installed programs. No scan finds them: a person names each one, in `apps remove`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{Approval, ApprovalRule, Effect, Group, Item, Target};
use crate::apps::{AppEntry, uninstall_command};
use crate::roots::Roots;

pub const APPS: &str = "apps";

const WHY_IT_ASKS: &str = "It cannot be undone. The uninstaller may open its own window, ask for \
                           admin rights or restart the PC.";

pub(super) const TARGET: Target = Target {
    id: APPS,
    group: Group::Apps,
    title: "Apps",
    why: "Installed programs that you name one by one; the uninstaller of each one removes it.",
    effect: Effect::CannotUndo,
    undo: false,
    admin: false,
    hidden: false,
    rule: ApprovalRule::Ask(WHY_IT_ASKS),
};

/// The app of an item, as it was when the plan was made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedApp {
    pub id: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    /// The program that will run, with its arguments.
    pub program: String,
    /// The texts of the registry that `program` was made from.
    pub uninstall: Option<String>,
    pub quiet_uninstall: Option<String>,
}

/// The item that removes `entry`. An error is a sentence for a person.
pub fn app_item(entry: &AppEntry, roots: &Roots) -> Result<Item, String> {
    Ok(Item {
        target: APPS.to_owned(),
        path: PathBuf::from(entry.name.as_deref().unwrap_or_default()),
        bytes: entry.bytes.unwrap_or(0),
        newest: None,
        unlisted: false,
        approval: Approval::Ask {
            reason: WHY_IT_ASKS.to_owned(),
        },
        model: None,
        autostart: None,
        change: Vec::new(),
        package: None,
        startup: None,
        app: Some(PlannedApp {
            id: entry.id.clone(),
            publisher: entry.publisher.clone(),
            version: entry.version.clone(),
            program: uninstall_command(entry, roots)?.to_string(),
            uninstall: entry.uninstall.clone(),
            quiet_uninstall: entry.quiet_uninstall.clone(),
        }),
    })
}
