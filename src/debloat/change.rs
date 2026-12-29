//! What turning a setting off changes.

use std::io;

use serde::{Deserialize, Serialize};

use super::registry::{OldValue, SettingsRegistry};
use super::settings::{Hive, Setting, Value};

/// One registry value that is not off yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingChange {
    /// Begins with `HKCU\` or `HKLM\`, also in a test home.
    pub key: String,
    pub name: String,
    pub from: OldValue,
    pub to: u32,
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
                to: value.off,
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
    let is_named = |value: &&Value| {
        changes
            .iter()
            .any(|change| change.key == full_key(value) && change.name == value.name)
    };
    for value in setting.values.iter().filter(is_named) {
        let place = format!(r"{}\{}", full_key(value), value.name);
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
                to: 0,
            };
            let expected =
                json!({"key": r"HKCU\Software\Test", "name": "Enabled", "from": saved, "to": 0});
            assert_eq!(serde_json::to_value(&change).unwrap(), expected);
            let read: SettingChange = serde_json::from_value(expected).unwrap();
            assert_eq!(read, change);
        }
    }
}
