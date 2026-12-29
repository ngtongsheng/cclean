//! The registry values of the settings. No other file reads them.

use std::io;

use serde::{Deserialize, Serialize};

use super::settings::Value;
use crate::approve::Place;
use crate::apps::test_key;

/// Which keys hold the settings of this call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsRegistry {
    /// A moved state folder, or cclean does not know yet where it runs.
    None,
    Pc,
    /// Stand-ins in `HKCU` and `HKLM` below this key of `HKEY_CURRENT_USER`.
    TestKey(String),
}

/// A value as it is now. Another type than `REG_DWORD` is kept as it was found. In JSON a missing
/// value is null and a number a number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OldValue {
    Missing,
    Number(u32),
    Other {
        /// The number that Windows has for the type.
        #[serde(rename = "type")]
        kind: u32,
        #[serde(rename = "data")]
        bytes: Vec<u8>,
    },
}

impl SettingsRegistry {
    /// For the copy with admin rights, which has no `Roots`.
    pub(crate) fn at(place: &Place) -> Self {
        match place {
            Place::Pc => Self::Pc,
            Place::TestHome(home) => Self::TestKey(test_key(home)),
            Place::MovedState => Self::None,
        }
    }
}

#[cfg(windows)]
impl SettingsRegistry {
    /// The key of `value` below one of the real hives.
    fn place(&self, value: &Value) -> io::Result<(winreg::HKEY, String)> {
        use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

        use super::settings::Hive;

        Ok(match (self, value.hive) {
            (Self::None, _) => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "with a moved state folder cclean leaves the settings of Windows alone",
                ));
            }
            (Self::Pc, Hive::User) => (HKEY_CURRENT_USER, value.key.to_owned()),
            (Self::Pc, Hive::Machine) => (HKEY_LOCAL_MACHINE, value.key.to_owned()),
            (Self::TestKey(test), Hive::User) => {
                (HKEY_CURRENT_USER, format!(r"{test}\HKCU\{}", value.key))
            }
            (Self::TestKey(test), Hive::Machine) => {
                (HKEY_CURRENT_USER, format!(r"{test}\HKLM\{}", value.key))
            }
        })
    }

    pub fn read(&self, value: &Value) -> io::Result<OldValue> {
        use winreg::RegKey;
        use winreg::enums::{KEY_READ, KEY_WOW64_64KEY, RegType};

        let (hive, path) = self.place(value)?;
        let found = RegKey::predef(hive)
            .open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)
            .and_then(|key| key.get_raw_value(value.name));
        let found = match found {
            Ok(found) => found,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(OldValue::Missing),
            Err(error) => return Err(error),
        };
        let number = <[u8; 4]>::try_from(&*found.bytes);
        Ok(match (found.vtype, number) {
            (RegType::REG_DWORD, Ok(bytes)) => OldValue::Number(u32::from_le_bytes(bytes)),
            (kind, _) => OldValue::Other {
                kind: kind as u32,
                bytes: found.bytes.into_owned(),
            },
        })
    }

    /// Writes the off value of `value`, and makes its key when there is none.
    pub(super) fn write_off(&self, value: &Value) -> io::Result<()> {
        use winreg::RegKey;
        use winreg::enums::{KEY_SET_VALUE, KEY_WOW64_64KEY};

        let (hive, path) = self.place(value)?;
        let (key, _) =
            RegKey::predef(hive).create_subkey_with_flags(path, KEY_SET_VALUE | KEY_WOW64_64KEY)?;
        key.set_value(value.name, &value.off)
    }

    /// Writes `old` with its own type. A value that was missing is deleted, and its key stays.
    pub(super) fn write_back(&self, value: &Value, old: &OldValue) -> io::Result<()> {
        use winreg::enums::{KEY_SET_VALUE, KEY_WOW64_64KEY};
        use winreg::{RegKey, RegValue};

        let (hive, path) = self.place(value)?;
        let key =
            RegKey::predef(hive).open_subkey_with_flags(path, KEY_SET_VALUE | KEY_WOW64_64KEY)?;
        match old {
            OldValue::Missing => key.delete_value(value.name),
            OldValue::Number(number) => key.set_value(value.name, number),
            OldValue::Other { kind, bytes } => {
                let vtype = value_type(*kind).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::InvalidData, "its old type is not known")
                })?;
                let bytes = bytes.as_slice().into();
                key.set_raw_value(value.name, &RegValue { bytes, vtype })
            }
        }
    }
}

/// The type that has this number in Windows.
#[cfg(windows)]
fn value_type(kind: u32) -> Option<winreg::enums::RegType> {
    use winreg::enums::RegType::{
        REG_BINARY, REG_DWORD, REG_DWORD_BIG_ENDIAN, REG_EXPAND_SZ, REG_FULL_RESOURCE_DESCRIPTOR,
        REG_LINK, REG_MULTI_SZ, REG_NONE, REG_QWORD, REG_RESOURCE_LIST,
        REG_RESOURCE_REQUIREMENTS_LIST, REG_SZ,
    };

    [
        REG_NONE,
        REG_SZ,
        REG_EXPAND_SZ,
        REG_BINARY,
        REG_DWORD,
        REG_DWORD_BIG_ENDIAN,
        REG_LINK,
        REG_MULTI_SZ,
        REG_RESOURCE_LIST,
        REG_FULL_RESOURCE_DESCRIPTOR,
        REG_RESOURCE_REQUIREMENTS_LIST,
        REG_QWORD,
    ]
    .into_iter()
    .find(|known| known.clone() as u32 == kind)
}

#[cfg(not(windows))]
impl SettingsRegistry {
    pub fn read(&self, _value: &Value) -> io::Result<OldValue> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn write_off(&self, _value: &Value) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn write_back(&self, _value: &Value, _old: &OldValue) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

    use super::SettingsRegistry;
    use crate::approve::Place;
    use crate::debloat::SETTINGS;

    #[test]
    fn on_the_pc_admin_settings_only_reach_the_two_policy_keys() {
        let registry = SettingsRegistry::at(&Place::Pc);
        let mut hives = Vec::new();
        for setting in SETTINGS.iter().filter(|setting| setting.admin) {
            for value in setting.values {
                let (hive, path) = registry.place(value).unwrap();
                let path = path.to_lowercase();
                assert!(path.starts_with(r"software\policies\"), "{path}");
                assert!(!path.contains(".."), "{path}");
                hives.push(hive);
            }
        }
        assert!(hives.contains(&HKEY_LOCAL_MACHINE) && hives.contains(&HKEY_CURRENT_USER));
        hives.retain(|hive| ![HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].contains(hive));
        assert!(hives.is_empty());
    }

    #[test]
    fn a_moved_state_folder_reaches_no_key() {
        let registry = SettingsRegistry::at(&Place::MovedState);
        assert!(registry.place(&SETTINGS[0].values[0]).is_err());
    }
}
