//! The Windows settings of a run that can be put back now.

use super::{NotPutBack, note};
use crate::debloat::{Kept, SettingChange, SettingsRegistry, check_put_back, setting};
use crate::history::ChangedSetting;
use crate::target::{Item, change_item};

const CHANGES_IT_BACK: &str = "It changes a setting of Windows back.";

/// One item for each of the settings `changed` that still has a value from the run. Why other
/// values stay goes to `left`; one that has its old value already is not worth a word.
pub(super) fn undo_items(
    changed: &[ChangedSetting],
    registry: &SettingsRegistry,
    left: &mut Vec<NotPutBack>,
) -> Vec<Item> {
    let mut items = Vec::new();
    for ChangedSetting { target, values } in changed {
        let Some(setting) = setting(target) else {
            note(left, target, Kept::Unknown.to_string());
            continue;
        };
        let mut back = Vec::new();
        for done in values {
            let change = SettingChange {
                from: done.to.clone(),
                to: done.from.clone(),
                ..done.clone()
            };
            match check_put_back(setting, registry, &change) {
                Ok(_) => back.push(change),
                Err(Kept::IsBack) => {}
                Err(kept) => note(left, target, kept.to_string()),
            }
        }
        if !back.is_empty() {
            items.push(change_item(setting, CHANGES_IT_BACK, back));
        }
    }
    items
}
