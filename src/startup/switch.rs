//! The switches of Windows for startup entries, as Task Manager and Settings write them. A task is
//! switched by the program of Windows for tasks. The entry itself is never touched. Those of the PC
//! need admin rights.

use super::{StartupEntry, StartupSource, StartupState, state_now};
use crate::apps::{sources, switch_task};
use crate::roots::Roots;

/// What became of a switch.
pub(crate) struct Switched {
    /// Also when the entry cannot be read any more: it may have been changed.
    pub changed: bool,
    /// An error is a sentence for a person.
    pub outcome: Result<(), String>,
}

/// Turns `entry` on or off and reads it again.
pub(crate) fn switch_and_look(roots: &Roots, entry: &StartupEntry, to: StartupState) -> Switched {
    let written = switch(roots, entry, to);
    let now = state_now(roots, entry);
    Switched {
        changed: now != Some(entry.state),
        outcome: written.and_then(|()| {
            if now == Some(to) {
                Ok(())
            } else {
                Err(format!("Windows does not show it as {} now.", to.word()))
            }
        }),
    }
}

fn switch(roots: &Roots, entry: &StartupEntry, to: StartupState) -> Result<(), String> {
    let places = sources(roots).ok_or("Startup entries are not changed here.")?;
    if entry.source == StartupSource::Task {
        return switch_task(&places, &entry.name, to == StartupState::On)
            .map_err(|why| format!("Windows did not switch this task: {why}"));
    }
    registry::write(&places, entry, to)
        .map_err(|err| format!("The switch could not be written: {err}"))
}

#[cfg(windows)]
mod registry {
    use std::io;
    use std::time::{SystemTime, UNIX_EPOCH};

    use winreg::enums::{KEY_SET_VALUE, KEY_WOW64_64KEY, RegType};
    use winreg::{RegKey, RegValue};

    use crate::apps::Sources;
    use crate::startup::sources::registry::{store_key, switch_key};
    use crate::startup::{StartupEntry, StartupSource, StartupState};

    /// From 1601, where the time of Windows starts, to 1970, in steps of 100 ns.
    const FROM_1601_TO_1970: u64 = 116_444_736_000_000_000;

    pub(super) fn write(
        places: &Sources<'_>,
        entry: &StartupEntry,
        to: StartupState,
    ) -> io::Result<()> {
        let access = KEY_SET_VALUE | KEY_WOW64_64KEY;
        if entry.source == StartupSource::Store {
            let (hive, path) = store_key(places);
            // The id is `store/<family>/<task>`.
            let key = entry.id.splitn(3, '/').skip(1).collect::<Vec<_>>();
            let state: u32 = match to {
                StartupState::On => 2,
                StartupState::Off => 1,
            };
            return RegKey::predef(hive)
                .open_subkey_with_flags(format!(r"{path}\{}", key.join(r"\")), access)?
                .set_value("State", &state);
        }
        let (hive, path) = switch_key(places, entry.source)
            .ok_or_else(|| io::Error::other("Windows has no such switch for it"))?;
        // Windows makes the key with the first switch.
        let (key, _) = RegKey::predef(hive).create_subkey_with_flags(path, access)?;
        let value = RegValue {
            bytes: approved(to, SystemTime::now()).to_vec().into(),
            vtype: RegType::REG_BINARY,
        };
        key.set_raw_value(&entry.name, &value)
    }

    /// The value for `to`: the first byte is the state, and the last 8 are when it was turned off.
    fn approved(to: StartupState, now: SystemTime) -> [u8; 12] {
        let mut bytes = [0; 12];
        match to {
            StartupState::On => bytes[0] = 2,
            StartupState::Off => {
                bytes[0] = 3;
                bytes[4..].copy_from_slice(&file_time(now).to_le_bytes());
            }
        }
        bytes
    }

    fn file_time(time: SystemTime) -> u64 {
        let since_1970 = time.duration_since(UNIX_EPOCH).unwrap_or_default();
        let steps = u64::try_from(since_1970.as_nanos() / 100).unwrap_or_default();
        FROM_1601_TO_1970 + steps
    }

    #[cfg(test)]
    mod tests {
        use std::time::{Duration, UNIX_EPOCH};

        use super::approved;
        use crate::startup::StartupState;

        #[test]
        fn off_holds_the_time_and_on_holds_none() {
            // 2020-01-01 00:00 UTC is 132223104000000000 in the time of Windows.
            let time = UNIX_EPOCH + Duration::from_secs(1_577_836_800);

            let off = approved(StartupState::Off, time);

            assert_eq!(off[..4], [3, 0, 0, 0]);
            assert_eq!(off[4..], 132_223_104_000_000_000_u64.to_le_bytes());
            assert_eq!(
                approved(StartupState::On, time),
                [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
            );
        }
    }
}

#[cfg(not(windows))]
mod registry {
    use std::io;

    use crate::apps::Sources;
    use crate::startup::{StartupEntry, StartupState};

    pub(super) fn write(
        _places: &Sources<'_>,
        _entry: &StartupEntry,
        _to: StartupState,
    ) -> io::Result<()> {
        Err(io::Error::other("this works only on Windows"))
    }
}
