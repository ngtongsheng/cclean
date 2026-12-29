//! The optimise items as targets. No scan finds them: `optimise` names them.

use std::path::PathBuf;
use std::time::SystemTime;

use super::{ApprovalRule, Effect, Group, Item, Target, approval};

/// Empties the DNS cache.
pub const FLUSH_DNS: &str = "flush-dns";
/// Deletes the icon and thumbnail caches.
pub const ICON_CACHE: &str = "icon-cache";
/// Cleans the component store with DISM.
pub const COMPONENT_CLEANUP: &str = "component-cleanup";
/// Checks the files of Windows with SFC.
pub const SYSTEM_FILES: &str = "system-files";
/// Trims the drive of Windows.
pub const TRIM: &str = "trim";

const ADMIN: ApprovalRule = ApprovalRule::Ask("It needs admin rights.");

/// In the order in which they are done.
pub(super) const TARGETS: [Target; 5] = [
    Target {
        id: FLUSH_DNS,
        group: Group::Optimise,
        title: "DNS cache",
        why: "Windows keeps the addresses of web sites here and looks them up again when needed.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: ICON_CACHE,
        group: Group::Optimise,
        title: "Icon and thumbnail cache",
        why: "Windows makes these small pictures again when needed, and folders with many photos \
              open slower once.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: COMPONENT_CLEANUP,
        group: Group::Optimise,
        title: "Component store cleanup",
        why: "Removes old versions of parts of Windows with DISM, which can take from minutes to \
              an hour. Windows also does this by itself at times.",
        effect: Effect::CannotUndo,
        undo: false,
        admin: true,
        hidden: false,
        rule: ADMIN,
    },
    Target {
        id: SYSTEM_FILES,
        group: Group::Optimise,
        title: "System file check",
        why: "Checks the files of Windows with SFC and repairs damaged ones, which can take from \
              minutes to an hour.",
        effect: Effect::Changes,
        undo: false,
        admin: true,
        hidden: false,
        rule: ADMIN,
    },
    Target {
        id: TRIM,
        group: Group::Optimise,
        title: "SSD trim",
        why: "Tells the drive of Windows which space is free. Windows also does this by itself at \
              times.",
        effect: Effect::Changes,
        undo: false,
        admin: true,
        hidden: false,
        rule: ADMIN,
    },
];

/// The item of an optimise target. `path` says what it is about.
pub fn optimise_item(target: &Target, path: PathBuf, bytes: u64) -> Item {
    Item {
        target: target.id.to_owned(),
        path,
        bytes,
        newest: None,
        unlisted: false,
        approval: approval(target, None, SystemTime::now()),
        model: None,
        app: None,
        autostart: None,
        change: Vec::new(),
        package: None,
        startup: None,
    }
}

/// Whether `id` names an optimise item.
pub fn is_optimise(id: &str) -> bool {
    TARGETS.iter().any(|target| target.id == id)
}
