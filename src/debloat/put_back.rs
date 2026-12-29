//! Putting back the old values of a setting. They come from a file, so a change counts only when its
//! key and name are compiled in and the value is still the one that cclean wrote.

use std::fmt;
use std::io;

use super::change::{SettingChange, full_name, value_of};
use super::registry::{OldValue, SettingsRegistry};
use super::settings::{Setting, Value};

/// Why a value stays as it is.
#[derive(Debug)]
pub(crate) enum Kept {
    /// It has its old value already.
    IsBack,
    /// It is not what cclean wrote any more.
    Changed,
    /// It is not in the compiled list, or cclean writes another value there.
    Unknown,
    /// Admin rights are not used to write this old value.
    NotAllowed,
    Unreadable(io::Error),
}

impl fmt::Display for Kept {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::IsBack => f.write_str("It has its old value already."),
            Self::Changed => f.write_str("It was changed after cclean turned it off."),
            Self::Unknown => f.write_str("cclean does not know this setting any more."),
            Self::NotAllowed => f.write_str("Its old value is not one that cclean may put back."),
            Self::Unreadable(err) => write!(f, "It could not be read: {err}"),
        }
    }
}

/// Whether `change`, from the value that cclean wrote to the old one, can be done now.
pub(crate) fn check_put_back(
    setting: &'static Setting,
    registry: &SettingsRegistry,
    change: &SettingChange,
) -> Result<&'static Value, Kept> {
    let value = value_of(setting, change).ok_or(Kept::Unknown)?;
    let off = OldValue::Number(value.off);
    if change.from != off {
        return Err(Kept::Unknown);
    }
    if setting.admin && !value.is_restorable(&change.to) {
        return Err(Kept::NotAllowed);
    }
    let now = registry.read(value).map_err(Kept::Unreadable)?;
    if now == change.to {
        Err(Kept::IsBack)
    } else if now != off {
        Err(Kept::Changed)
    } else {
        Ok(value)
    }
}

/// The `changes` that are still to be written, each with its compiled value. One whose value is back
/// already is left out; any other reason to keep one keeps them all.
pub(crate) fn still_to_write<'a>(
    setting: &'static Setting,
    registry: &SettingsRegistry,
    changes: &'a [SettingChange],
) -> Result<Vec<(&'static Value, &'a SettingChange)>, Kept> {
    let mut to_write = Vec::new();
    for change in changes {
        match check_put_back(setting, registry, change) {
            Ok(value) => to_write.push((value, change)),
            Err(Kept::IsBack) => {}
            Err(kept) => return Err(kept),
        }
    }
    match (to_write.is_empty(), changes.is_empty()) {
        (false, _) => Ok(to_write),
        (true, false) => Err(Kept::IsBack),
        (true, true) => Err(Kept::Unknown),
    }
}

/// Checks all `changes`, and only when none is in the way writes them and looks whether Windows
/// kept them. The copy with admin rights uses it too. An error is a sentence for a person.
pub(crate) fn put_back(
    setting: &'static Setting,
    registry: &SettingsRegistry,
    changes: &[SettingChange],
) -> Result<(), String> {
    let to_write = still_to_write(setting, registry, changes).map_err(|kept| kept.to_string())?;
    for (value, change) in to_write {
        let old = &change.to;
        let place = full_name(value);
        registry
            .write_back(value, old)
            .map_err(|err| format!("{place} could not be written: {err}"))?;
        match registry.read(value) {
            Ok(now) if now == *old => {}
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
