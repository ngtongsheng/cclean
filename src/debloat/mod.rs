//! The Windows extras that can go off.

mod change;
mod put_back;
mod registry;
mod settings;

use std::io;

pub use change::{SettingChange, changes};
pub(crate) use change::{check_restorable, is_changed, turn_off, turn_off_as_admin};
pub(crate) use put_back::{Kept, check_put_back, put_back};
pub use registry::{OldValue, SettingsRegistry};
pub use settings::{Hive, SETTINGS, Setting, Topic, Value};

/// The settings as they are now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsListing {
    pub items: Vec<FoundSetting>,
    /// Settings with a value that could not be read; they are not in `items`.
    pub unreadable: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundSetting {
    pub setting: &'static Setting,
    /// All its values are off.
    pub off: bool,
}

/// The setting with this id.
pub fn setting(id: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|setting| setting.id == id)
}

/// Reads every setting and changes nothing. Without a registry there are none.
pub fn list_settings(registry: &SettingsRegistry) -> SettingsListing {
    if *registry == SettingsRegistry::None {
        return SettingsListing {
            items: Vec::new(),
            unreadable: 0,
        };
    }
    listing(|value| registry.read(value))
}

fn listing(read: impl Fn(&Value) -> io::Result<OldValue>) -> SettingsListing {
    let mut items = Vec::new();
    let mut unreadable = 0;
    for setting in &SETTINGS {
        match is_off(setting, &read) {
            Ok(off) => items.push(FoundSetting { setting, off }),
            Err(_) => unreadable += 1,
        }
    }
    SettingsListing { items, unreadable }
}

fn is_off(setting: &Setting, read: impl Fn(&Value) -> io::Result<OldValue>) -> io::Result<bool> {
    let mut off = true;
    // Every value is read, so one that cannot be read is not missed behind one that is on.
    for value in setting.values {
        off &= value.is_off(&read(value)?);
    }
    Ok(off)
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::{OldValue, SETTINGS, listing};

    #[test]
    fn a_setting_with_an_unreadable_value_is_left_out_and_counted() {
        let found = listing(|value| match value.name {
            "PeriodInNanoSeconds" => Err(io::ErrorKind::PermissionDenied.into()),
            _ => Ok(OldValue::Missing),
        });

        assert_eq!(found.unreadable, 1);
        assert_eq!(found.items.len(), SETTINGS.len() - 1);
        assert!(found.items.iter().all(|item| !item.off));
        assert!(
            !found
                .items
                .iter()
                .any(|i| i.setting.id == "feedback-questions")
        );
    }
}
