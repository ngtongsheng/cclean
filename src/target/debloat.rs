//! The Windows settings as targets. No scan finds them: `debloat` lists them.

use std::io;
use std::path::PathBuf;

use super::{Approval, ApprovalRule, Effect, Group, Item, Target};
use crate::debloat::{SETTINGS, Setting, SettingChange, SettingsRegistry, changes};

pub(super) const TARGETS: [Target; SETTINGS.len()] = {
    let mut targets = [const { target(&SETTINGS[0]) }; SETTINGS.len()];
    let mut index = 1;
    while index < SETTINGS.len() {
        targets[index] = target(&SETTINGS[index]);
        index += 1;
    }
    targets
};

/// The item that turns `setting` off, or `None` when it is off already.
pub fn setting_item(setting: &Setting, registry: &SettingsRegistry) -> io::Result<Option<Item>> {
    let change = changes(setting, registry)?;
    Ok((!change.is_empty()).then(|| change_item(setting, setting.asks, change)))
}

/// The item that does `change` to `setting`. `asks` is why it needs a yes.
pub(crate) fn change_item(setting: &Setting, asks: &str, change: Vec<SettingChange>) -> Item {
    Item {
        target: setting.id.to_owned(),
        path: PathBuf::from(setting.title),
        bytes: 0,
        newest: None,
        unlisted: false,
        approval: Approval::Ask {
            reason: asks.to_owned(),
        },
        model: None,
        app: None,
        autostart: None,
        change,
    }
}

const fn target(setting: &Setting) -> Target {
    Target {
        id: setting.id,
        group: Group::Debloat,
        title: setting.title,
        why: setting.why,
        effect: Effect::Changes,
        undo: true,
        admin: setting.admin,
        hidden: false,
        rule: ApprovalRule::Ask(setting.asks),
    }
}
