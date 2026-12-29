//! What turning a setting off changes, and putting it back.

use std::io;

use serde::{Deserialize, Serialize};

use super::registry::{OldValue, SettingsRegistry};
use super::settings::{Hive, Setting, Value};

/// One registry value with what it is and what it is to be: off, or for an undo its old value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingChange {
    /// Begins with `HKCU\` or `HKLM\`, also in a test home.
    pub key: String,
    pub name: String,
    pub from: OldValue,
    pub to: OldValue,
}

/// The values of `setting` that are not off, as they are now. Empty when the setting is off.
pub fn changes(setting: &Setting, registry: &SettingsRegistry) -> io::Result<Vec<SettingChange>> {
    let mut changes = Vec::new();
    for value in setting.values {
        let from = registry.read(value)?;
        if !value.is_off(&from) {
            changes.push(SettingChange {
                key: full_key(value),
                name: value.name.to_owned(),
                from,
                to: OldValue::Number(value.off),
            });
        }
    }
    Ok(changes)
}

/// Writes the values that `changes` names, and looks whether Windows kept them. The keys and the
/// values come from `setting`. An error is a sentence for a person.
pub(crate) fn turn_off(
    setting: &Setting,
    registry: &SettingsRegistry,
    changes: &[SettingChange],
) -> Result<(), String> {
    for (value, _) in named(setting, changes) {
        let place = full_name(value);
        registry
            .write_off(value)
            .map_err(|err| format!("{place} could not be written: {err}"))?;
        match registry.read(value) {
            Ok(OldValue::Number(now)) if now == value.off => {}
            Ok(_) => return Err(format!("{place} was written, but Windows did not keep it")),
            Err(err) => {
                return Err(format!(
                    "{place} was written, but could not be read again: {err}"
                ));
            }
        }
    }
    Ok(())
}

/// What the copy with admin rights does. It gets no value from the plan: it reads them again and
/// writes nothing when one could not be put back. A setting that is off already stays as it is.
pub(crate) fn turn_off_as_admin(
    setting: &Setting,
    registry: &SettingsRegistry,
) -> Result<(), String> {
    let changes =
        changes(setting, registry).map_err(|err| format!("It could not be read: {err}"))?;
    check_restorable(setting, &changes)?;
    turn_off(setting, registry, &changes)
}

/// Whether the copy with admin rights may put back all old values of `changes`.
pub(crate) fn check_restorable(setting: &Setting, changes: &[SettingChange]) -> Result<(), String> {
    match named(setting, changes).find(|(value, change)| !value.is_restorable(&change.from)) {
        Some((value, _)) => Err(format!(
            "{} has a value that cclean does not know and could not put back, so it was left alone.",
            full_name(value)
        )),
        None => Ok(()),
    }
}

/// Whether one of `changes` is no longer as it was before. A write that failed can have done a
/// part, and unreadable counts as changed.
pub(crate) fn is_changed(
    setting: &Setting,
    registry: &SettingsRegistry,
    changes: &[SettingChange],
) -> bool {
    named(setting, changes)
        .any(|(value, change)| registry.read(value).ok().as_ref() != Some(&change.from))
}

/// The compiled value that `change` names.
pub(super) fn value_of(
    setting: &'static Setting,
    change: &SettingChange,
) -> Option<&'static Value> {
    setting
        .values
        .iter()
        .find(|value| change.key == full_key(value) && change.name == value.name)
}

/// The compiled values of `setting` that `changes` names.
fn named<'a>(
    setting: &'a Setting,
    changes: &'a [SettingChange],
) -> impl Iterator<Item = (&'a Value, &'a SettingChange)> {
    setting.values.iter().filter_map(|value| {
        let is_named =
            |change: &&SettingChange| change.key == full_key(value) && change.name == value.name;
        changes.iter().find(is_named).map(|change| (value, change))
    })
}

pub(super) fn full_name(value: &Value) -> String {
    format!(r"{}\{}", full_key(value), value.name)
}

fn full_key(value: &Value) -> String {
    let hive = match value.hive {
        Hive::User => "HKCU",
        Hive::Machine => "HKLM",
    };
    format!(r"{hive}\{}", value.key)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{OldValue, SettingChange};

    #[test]
    fn each_kind_of_old_value_is_saved_and_read_again() {
        let other = OldValue::Other {
            kind: 1,
            bytes: vec![48, 0, 0, 0],
        };
        for (from, saved) in [
            (OldValue::Missing, json!(null)),
            (OldValue::Number(3), json!(3)),
            (other, json!({"type": 1, "data": [48, 0, 0, 0]})),
        ] {
            let change = SettingChange {
                key: r"HKCU\Software\Test".to_owned(),
                name: "Enabled".to_owned(),
                from,
                to: OldValue::Number(0),
            };
            let expected =
                json!({"key": r"HKCU\Software\Test", "name": "Enabled", "from": saved, "to": 0});
            assert_eq!(serde_json::to_value(&change).unwrap(), expected);
            let read: SettingChange = serde_json::from_value(expected).unwrap();
            assert_eq!(read, change);
        }
    }
}
