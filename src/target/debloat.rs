//! The Windows settings as targets. No scan finds them: `debloat` lists them.

use super::{ApprovalRule, Effect, Group, Target};
use crate::debloat::{SETTINGS, Setting};

pub(super) const TARGETS: [Target; SETTINGS.len()] = {
    let mut targets = [const { target(&SETTINGS[0]) }; SETTINGS.len()];
    let mut index = 1;
    while index < SETTINGS.len() {
        targets[index] = target(&SETTINGS[index]);
        index += 1;
    }
    targets
};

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
