//! The bin of Windows: the `trash` crate, and what the registry says about the bin of each drive.

use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, UNIX_EPOCH};

use trash::TrashItem;
use trash::os_limited;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::types::FromRegValue;
use winreg::{RegKey, RegValue};

use super::Listed;
use super::limits::TURNED_OFF;
use crate::approve::launch::{hide_console, system_root};
use crate::clean::lies_in;
use crate::disk::fixed_drives;

const VOLUMES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
const POLICIES: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
const NO_VALUES: &str = "Windows does not say what the Recycle Bin of this drive takes.";

pub(super) fn list() -> Result<Vec<Listed>, String> {
    Ok(items()?
        .into_iter()
        .map(|item| Listed {
            put_in: u64::try_from(item.time_deleted)
                .ok()
                .map(|secs| UNIX_EPOCH + Duration::from_secs(secs)),
            original: Some(item.original_path()),
            path: PathBuf::from(item.id),
        })
        .collect())
}

pub(super) fn remove(paths: &[PathBuf]) -> Result<(), String> {
    let mut chosen = items()?;
    chosen.retain(|item| paths.iter().any(|path| path.as_os_str() == item.id));
    os_limited::purge_all(&chosen).map_err(|err| err.to_string())
}

/// `trash` 5.4.2 asks Windows only to recycle, so what the bin does not take stays where it is.
/// Older versions deleted it for good: look at `delete` in its `windows.rs` before an update.
pub(super) fn put_in(path: &Path) -> Result<(), String> {
    trash::delete(path).map_err(|err| err.to_string())
}

fn items() -> Result<Vec<TrashItem>, String> {
    os_limited::list().map_err(|err| err.to_string())
}

/// Below how many bytes something must stay for the bin of the drive that holds `path`.
pub(super) fn limit(path: &Path) -> Result<u64, String> {
    let drives = fixed_drives().ok_or("Windows does not list its drives.")?;
    let drive = drives
        .iter()
        .filter(|drive| lies_in(&drive.path)(path))
        // A folder can have its own drive mounted in it, and the closest one holds the files.
        .max_by_key(|drive| drive.path.as_os_str().len())
        .ok_or("It is not on a drive that is built in, so there may be no Recycle Bin for it.")?;
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let policy = value(hive, POLICIES, "NoRecycleFiles")
            .map_err(|err| format!("The rules for the Recycle Bin could not be read: {err}"))?;
        if is_turned_off(policy.as_ref())? {
            return Err(TURNED_OFF.to_owned());
        }
    }
    let key = format!(r"{VOLUMES}\{}", volume_of(&drive.path)?);
    let read = |name| value(HKEY_CURRENT_USER, &key, name).map_err(|_| NO_VALUES.to_owned());
    capacity(
        read("MaxCapacity")?.as_ref(),
        read("NukeOnDelete")?.as_ref(),
    )
}

/// `None` when the key or the value is missing.
fn value(hive: winreg::HKEY, key: &str, name: &str) -> io::Result<Option<RegValue<'static>>> {
    let found = RegKey::predef(hive)
        .open_subkey(key)
        .and_then(|key| key.get_raw_value(name));
    match found {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

/// Whether a policy turns the bin off. Without the value it does not.
fn is_turned_off(no_recycle_files: Option<&RegValue>) -> Result<bool, String> {
    no_recycle_files.map_or(Ok(false), |value| {
        u32::from_reg_value(value)
            .map(|number| number != 0)
            .map_err(|_| "A rule for the Recycle Bin has a value that is no number.".to_owned())
    })
}

/// The size of the bin of one drive in bytes, from its two values.
fn capacity(
    max_capacity: Option<&RegValue>,
    nuke_on_delete: Option<&RegValue>,
) -> Result<u64, String> {
    let number = |value: Option<&RegValue>| {
        value
            .and_then(|value| u32::from_reg_value(value).ok())
            .ok_or_else(|| NO_VALUES.to_owned())
    };
    if number(nuke_on_delete)? != 0 {
        return Err(TURNED_OFF.to_owned());
    }
    match number(max_capacity)? {
        0 => Err("The Recycle Bin of this drive has no room.".to_owned()),
        megabytes => Ok(u64::from(megabytes) * 1024 * 1024),
    }
}

/// The name of the drive in the registry, `{guid}`.
fn volume_of(mount_point: &Path) -> Result<String, String> {
    let cannot = |err: io::Error| format!("Windows could not be asked about this drive: {err}");
    let mut command = Command::new(
        system_root()
            .map_err(cannot)?
            .join(r"System32\mountvol.exe"),
    );
    command.arg(mount_point).arg("/L").stdin(Stdio::null());
    hide_console(&mut command);
    let output = command.output().map_err(cannot)?;
    // An error is a text in the language of Windows, which is no volume.
    volume_in(&String::from_utf8_lossy(&output.stdout))
        .filter(|_| output.status.success())
        .ok_or_else(|| "Windows does not know the volume of this drive.".to_owned())
}

/// `{guid}` out of `\\?\Volume{guid}\`, when `answer` is that and nothing else.
fn volume_in(answer: &str) -> Option<String> {
    let volume = answer
        .trim()
        .strip_prefix(r"\\?\Volume")?
        .strip_suffix('\\')?;
    let guid = volume.strip_prefix('{')?.strip_suffix('}')?;
    let groups: Vec<&str> = guid.split('-').collect();
    let is_guid = groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.bytes().all(|digit| digit.is_ascii_hexdigit()));
    is_guid.then(|| volume.to_owned())
}

#[cfg(test)]
mod tests {
    use winreg::enums::RegType::{self, REG_DWORD, REG_SZ};

    use super::*;

    const GUID: &str = "{0a1B2c3D-0000-4444-8888-0123456789ab}";

    fn raw(vtype: RegType, bytes: &[u8]) -> Option<RegValue<'static>> {
        Some(RegValue {
            bytes: bytes.to_vec().into(),
            vtype,
        })
    }

    fn number(number: u32) -> Option<RegValue<'static>> {
        raw(REG_DWORD, &number.to_le_bytes())
    }

    #[test]
    fn the_capacity_is_in_megabytes_and_the_bin_must_be_on() {
        let of = |max: u32, nuke: u32| capacity(number(max).as_ref(), number(nuke).as_ref());

        assert_eq!(of(50_000, 0), Ok(50_000 * 1024 * 1024));
        assert_eq!(of(u32::MAX, 0), Ok(u64::from(u32::MAX) * 1024 * 1024));
        assert_eq!(of(50_000, 1), Err(TURNED_OFF.to_owned()));
        assert!(of(0, 0).unwrap_err().contains("no room"));
    }

    #[test]
    fn a_missing_or_odd_value_is_no_capacity() {
        let good = number(0);
        for odd in [None, raw(REG_SZ, b"5\0\0\0"), raw(REG_DWORD, &[1, 0])] {
            let unknown = Err(NO_VALUES.to_owned());
            assert_eq!(capacity(odd.as_ref(), good.as_ref()), unknown);
            assert_eq!(capacity(number(50_000).as_ref(), odd.as_ref()), unknown);
        }
    }

    #[test]
    fn a_policy_turns_the_bin_off_and_an_odd_one_is_an_error() {
        assert_eq!(is_turned_off(None), Ok(false));
        assert_eq!(is_turned_off(number(0).as_ref()), Ok(false));
        assert_eq!(is_turned_off(number(1).as_ref()), Ok(true));
        assert!(is_turned_off(raw(REG_SZ, b"0\0\0\0").as_ref()).is_err());
    }

    #[test]
    fn only_the_name_of_one_volume_is_taken_from_the_answer() {
        let line = format!(r"\\?\Volume{GUID}\");

        assert_eq!(
            volume_in(&format!("    {line}\r\n\r\n")),
            Some(GUID.to_owned())
        );
        for odd in [
            "",
            "The system cannot find the file specified.\r\n",
            GUID,
            &format!("{line}\r\n{line}"),
            r"\\?\Volume{}\",
            r"\\?\Volume{0a1b2c3d-0000-4444-8888-0123456789xy}\",
            r"\\?\Volume{0a1b2c3d-0000-4444-8888}\",
        ] {
            assert_eq!(volume_in(odd), None, "{odd}");
        }
    }
}
