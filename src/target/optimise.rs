//! The optimise items as targets. No scan finds them: `optimise` names them.

use std::path::PathBuf;

use super::{Approval, ApprovalRule, Effect, Group, Item, Target};

/// Empties the DNS cache.
pub const FLUSH_DNS: &str = "flush-dns";
/// Deletes the icon and thumbnail caches.
pub const ICON_CACHE: &str = "icon-cache";

pub(super) const TARGETS: [Target; 2] = [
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
];

/// The free item of an optimise target. `path` says what it is about.
pub fn optimise_item(target: &Target, path: PathBuf, bytes: u64) -> Item {
    Item {
        target: target.id.to_owned(),
        path,
        bytes,
        newest: None,
        unlisted: false,
        approval: Approval::Free,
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
