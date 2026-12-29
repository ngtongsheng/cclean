//! The registry values of the settings. No other file reads them.

use std::io;

use serde::{Deserialize, Serialize};

use super::settings::Value;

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
}

#[cfg(not(windows))]
impl SettingsRegistry {
    pub fn read(&self, _value: &Value) -> io::Result<OldValue> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn write_off(&self, _value: &Value) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
