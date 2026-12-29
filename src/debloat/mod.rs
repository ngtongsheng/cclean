//! The Windows extras that can go off.

mod change;
mod packages;
mod put_back;
mod registry;
mod settings;
mod store_apps;

use std::io;

pub use change::{SettingChange, changes};
pub(crate) use change::{check_restorable, is_changed, turn_off, turn_off_as_admin};
pub use packages::{Package, Packages, package_of};
pub(crate) use put_back::{Kept, check_put_back, put_back, still_to_write};
pub use registry::{OldValue, SettingsRegistry};
pub use settings::{Hive, SETTINGS, Setting, Topic, Value};
pub use store_apps::{STORE_APPS, StoreApp, store_app};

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

/// A Store app of the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FoundStoreApp {
    pub app: &'static StoreApp,
    pub installed: bool,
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

/// Looks which Store apps of the list are installed and changes nothing. One that Windows keeps is
/// left out, and with a moved state folder there are none. An error is why the packages could not be
/// read.
pub fn list_store_apps(packages: &Packages) -> Result<Vec<FoundStoreApp>, String> {
    if *packages == Packages::None {
        return Ok(Vec::new());
    }
    let installed = packages.list()?;
    Ok(STORE_APPS
        .iter()
        .filter_map(|app| {
            let package = package_of(app, &installed);
            package
                .is_none_or(|package| package.removable)
                .then_some(FoundStoreApp {
                    app,
                    installed: package.is_some(),
                })
        })
        .collect())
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
