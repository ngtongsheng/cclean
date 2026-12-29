//! The job of `windows-update-cache`. It stops no service, so files in use stay.

use std::fs;
use std::io;
use std::path::Path;
use std::time::SystemTime;

use super::jobs::Cleared;
use crate::approve::launch::system_root;
use crate::clean::{Deletion, LeftReason, ProtectedPaths, delete_root_children};
use crate::scan::is_link;
use crate::target::update_cache_folder;

pub(super) fn clear(made: Option<SystemTime>) -> Result<Cleared, String> {
    let made = trusted(made, SystemTime::now())?;
    let waits = waits_for_restart()
        .map_err(|err| format!("Windows did not say whether it waits for a restart: {err}"))?;
    if waits {
        return Err(
            "Windows waits for a restart to finish an update and may still need these files. \
             Restart the PC and try again."
                .to_owned(),
        );
    }
    let windows =
        system_root().map_err(|err| format!("Windows did not say where its folder is: {err}"))?;
    empty_folder(&update_cache_folder(&windows), made)
}

/// The time of the plan is the cut: what is newer stays. One that is missing or lies ahead says
/// nothing about what the person saw, so then nothing is deleted.
fn trusted(made: Option<SystemTime>, now: SystemTime) -> Result<SystemTime, String> {
    made.filter(|made| *made <= now)
        .ok_or_else(|| "The plan has no usable time, so nothing was deleted.".to_owned())
}

/// Windows Update makes this key when an update needs a restart, and it is gone after the restart.
#[cfg(windows)]
fn waits_for_restart() -> io::Result<bool> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    const KEY: &str =
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired";
    match RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(KEY) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err),
    }
}

#[cfg(not(windows))]
fn waits_for_restart() -> io::Result<bool> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Deletes what is in `folder` and is not newer than `made`. The folder itself stays, and no link
/// is entered or deleted.
fn empty_folder(folder: &Path, made: SystemTime) -> Result<Cleared, String> {
    // The delete looks at the folder and what is in it, not at what leads there.
    if let Some(parent) = folder.parent()
        && fs::symlink_metadata(parent).is_ok_and(|meta| is_link(&meta))
    {
        return Err(format!("{} is a link.", parent.display()));
    }
    // The normal cclean protects the Windows folder. This job may delete in this one part of it.
    let nothing = ProtectedPaths::new(Vec::new());
    let mut deletion = Deletion::of_plan(&nothing, &nothing, made);
    delete_root_children(folder, &[], None, &mut deletion);

    let (failed, in_use): (Vec<_>, Vec<_>) = deletion
        .left
        .iter()
        // A newer file stays as meant: it is neither in use nor a failure.
        .filter(|left| left.reason != LeftReason::Changed)
        .partition(|left| left.reason == LeftReason::Refused);
    let failure = failed.first().map(|first| {
        format!(
            "Could not be deleted: {}. The first is {}: {}.",
            failed.len(),
            first.path.display(),
            first.message.trim_end_matches('.')
        )
    });
    Ok(Cleared {
        freed_bytes: deletion.freed_bytes,
        deleted_something: deletion.deleted_something,
        in_use: in_use.len(),
        failure,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::thread::sleep;
    use std::time::{Duration, SystemTime};

    use super::{empty_folder, trusted};

    /// A time of plan that is later than what was written before, on any clock.
    fn after_now() -> SystemTime {
        sleep(Duration::from_millis(30));
        let now = SystemTime::now();
        sleep(Duration::from_millis(30));
        now
    }

    #[test]
    fn a_file_newer_than_the_plan_stays() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("a")).unwrap();
        fs::write(dir.path().join("a/old.cab"), [b'x'; 10]).unwrap();
        let made = after_now();
        fs::write(dir.path().join("a/new.cab"), [b'x'; 5]).unwrap();
        fs::write(dir.path().join("later.cab"), [b'x'; 5]).unwrap();

        let cleared = empty_folder(dir.path(), made).unwrap();

        assert_eq!(cleared.freed_bytes, 10);
        assert_eq!((cleared.in_use, cleared.failure), (0, None));
        assert!(!dir.path().join("a/old.cab").exists());
        assert!(dir.path().join("a/new.cab").exists());
        assert!(dir.path().join("later.cab").exists());
    }

    #[test]
    fn a_time_of_plan_that_is_missing_or_ahead_is_not_trusted() {
        let now = SystemTime::now();

        assert_eq!(trusted(Some(now), now), Ok(now));
        assert!(trusted(None, now).is_err());
        assert!(trusted(Some(now + Duration::from_secs(1)), now).is_err());
    }

    #[test]
    fn a_folder_is_emptied_and_stays() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Download");
        fs::create_dir_all(folder.join("a/b")).unwrap();
        fs::write(folder.join("a/b/one.cab"), [b'x'; 10]).unwrap();
        fs::write(folder.join("two.cab"), [b'x'; 5]).unwrap();
        fs::write(dir.path().join("beside.txt"), b"x").unwrap();

        let cleared = empty_folder(&folder, after_now()).unwrap();

        assert_eq!(cleared.freed_bytes, 15);
        assert!(cleared.deleted_something);
        assert_eq!((cleared.in_use, cleared.failure), (0, None));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        assert!(dir.path().join("beside.txt").exists());
    }

    #[test]
    fn a_folder_that_is_not_there_is_no_failure() {
        let dir = tempfile::tempdir().unwrap();

        let cleared = empty_folder(&dir.path().join("Download"), after_now()).unwrap();

        assert_eq!((cleared.in_use, cleared.failure), (0, None));
        assert!(!cleared.deleted_something);
    }

    #[cfg(windows)]
    #[test]
    fn a_held_file_stays_and_is_counted() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = tempfile::tempdir().unwrap();
        let held = dir.path().join("a/held.cab");
        fs::create_dir(dir.path().join("a")).unwrap();
        fs::write(&held, [b'x'; 10]).unwrap();
        fs::write(dir.path().join("a/free.cab"), [b'x'; 5]).unwrap();
        let _handle = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&held)
            .unwrap();

        let cleared = empty_folder(dir.path(), after_now()).unwrap();
        assert_eq!(cleared.freed_bytes, 5);
        assert!(cleared.deleted_something);
        assert_eq!((cleared.in_use, cleared.failure), (1, None));

        let cleared = empty_folder(dir.path(), after_now()).unwrap();
        assert!(held.exists() && !cleared.deleted_something);
        assert_eq!((cleared.in_use, cleared.failure), (1, None));
    }

    #[cfg(windows)]
    #[test]
    fn a_junction_is_never_entered() {
        use std::path::Path;

        let create_junction = |link: &Path, target: &Path| {
            use std::os::windows::process::CommandExt;

            let output = std::process::Command::new("cmd")
                .raw_arg(format!(
                    "/C mklink /J \"{}\" \"{}\"",
                    link.display(),
                    target.display()
                ))
                .output()
                .unwrap();
            assert!(output.status.success());
        };
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside");
        let kept = outside.join("Download/kept.txt");
        fs::create_dir_all(kept.parent().unwrap()).unwrap();
        fs::write(&kept, b"x").unwrap();
        let folder = dir.path().join("Download");
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("a.cab"), b"x").unwrap();
        create_junction(&folder.join("inside"), &outside);
        let link = dir.path().join("link");
        create_junction(&link, &outside);

        let cleared = empty_folder(&folder, after_now()).unwrap();
        assert_eq!((cleared.freed_bytes, cleared.failure), (1, None));

        // Neither when the folder is one, nor when it lies in one.
        assert!(empty_folder(&link, after_now()).unwrap().failure.is_some());
        assert!(empty_folder(&link.join("Download"), after_now()).is_err());
        assert!(kept.exists());
    }
}
