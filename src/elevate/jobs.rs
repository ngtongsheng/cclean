//! What each admin target does. A job takes no path, command or registry key from a plan, an
//! argument or a file: each is written here or read from a place that only an admin can change.
//! It gets the time of the plan, which can only keep files.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::SystemTime;

use super::{JobReport, update_cache};
use crate::approve::Place;
use crate::debloat::{Setting, SettingsRegistry, setting, turn_off_as_admin};
use crate::history::ItemResult;
use crate::target::{ADMIN_TEST, UPDATE_CACHE};

/// The error of a job is a sentence that says what went wrong.
enum Job {
    /// Works on the real PC only; in a test home a file answers for it.
    OnPc(fn(Option<SystemTime>) -> Result<Cleared, String>),
    /// Has its own keys in a test home, so it works there too.
    TurnOff(&'static Setting),
}

/// What a job did.
#[derive(Debug, Default)]
pub(super) struct Cleared {
    pub freed_bytes: u64,
    pub deleted_something: bool,
    /// How many files are still there because they are in use.
    pub in_use: usize,
    /// What went wrong other than files in use.
    pub failure: Option<String>,
}

impl Cleared {
    fn result(&self) -> ItemResult {
        if self.failure.is_some() {
            ItemResult::Failed
        } else if self.in_use > 0 && !self.deleted_something {
            ItemResult::Skipped
        } else {
            ItemResult::Done
        }
    }

    fn error(&self) -> Option<String> {
        let in_use = match self.in_use {
            0 => None,
            1 => Some("1 file is in use and stayed.".to_owned()),
            count => Some(format!("{count} files are in use and stayed.")),
        };
        match (&self.failure, in_use) {
            (Some(failure), Some(in_use)) => Some(format!("{failure} {in_use}")),
            (Some(failure), None) => Some(failure.clone()),
            (None, in_use) => in_use,
        }
    }
}

/// Every target with `admin` needs one here.
fn job(id: &str) -> Option<Job> {
    match id {
        ADMIN_TEST => Some(Job::OnPc(open_software_key)),
        UPDATE_CACHE => Some(Job::OnPc(update_cache::clear)),
        _ => setting(id)
            .filter(|setting| setting.admin)
            .map(Job::TurnOff),
    }
}

/// `made` is when the plan was made, `None` when it does not say.
pub(super) fn run(id: &str, place: &Place, made: Option<SystemTime>) -> JobReport {
    let done = match (place, job(id)) {
        (Place::MovedState, _) => Err("CCLEAN_HOME is set, so nothing runs here.".to_owned()),
        (_, None) => Err("cclean has no job for this.".to_owned()),
        (Place::Pc, Some(Job::OnPc(job))) => job(made),
        (Place::TestHome(home), Some(Job::OnPc(_))) => stand_in(home, id)
            .unwrap_or_else(|| Err(format!("There is no stand-ins/{id}.txt.")))
            .map(|()| Cleared::default()),
        (_, Some(Job::TurnOff(setting))) => turn_setting_off(setting, place),
    };
    let (result, freed_bytes, error) = match done {
        Ok(cleared) => (cleared.result(), cleared.freed_bytes, cleared.error()),
        Err(why) => (ItemResult::Failed, 0, Some(why)),
    };
    JobReport {
        target: id.to_owned(),
        result,
        freed_bytes,
        error,
    }
}

/// What the file of a test home says about a job: `done`, or why it fails. `None` without a file.
fn stand_in(home: &Path, id: &str) -> Option<Result<(), String>> {
    let path = home.join("stand-ins").join(format!("{id}.txt"));
    match fs::read_to_string(&path) {
        Ok(text) if text.trim() == "done" => Some(Ok(())),
        Ok(text) => Some(Err(text.trim().to_owned())),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => Some(Err(format!("{}: {err}", path.display()))),
    }
}

/// In a test home a file can only make it fail. Its work is real, on the test key.
fn turn_setting_off(setting: &Setting, place: &Place) -> Result<Cleared, String> {
    if let Place::TestHome(home) = place
        && let Some(said) = stand_in(home, setting.id)
    {
        said?;
    }
    turn_off_as_admin(setting, &SettingsRegistry::at(place)).map(|()| Cleared::default())
}

/// Only an admin can open this key for writing. Nothing is written.
#[cfg(windows)]
fn open_software_key(_made: Option<SystemTime>) -> Result<Cleared, String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_WRITE};

    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags("SOFTWARE", KEY_WRITE)
        .map(|_| Cleared::default())
        .map_err(|err| format!(r"Windows did not open HKLM\SOFTWARE for writing: {err}"))
}

#[cfg(not(windows))]
fn open_software_key(_made: Option<SystemTime>) -> Result<Cleared, String> {
    Err("This works only on Windows.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Cleared, job};
    use crate::history::ItemResult;
    use crate::target::{needs_admin, targets};

    #[test]
    fn every_admin_target_has_a_job_and_no_other_has() {
        for target in targets() {
            assert_eq!(
                job(target.id).is_some(),
                needs_admin(target.id),
                "{}",
                target.id
            );
        }
    }

    #[test]
    fn files_in_use_are_named_and_only_another_failure_fails() {
        let outcome = |deleted_something, in_use, failure: Option<&str>| {
            let cleared = Cleared {
                freed_bytes: 0,
                deleted_something,
                in_use,
                failure: failure.map(str::to_owned),
            };
            (cleared.result(), cleared.error().unwrap_or_default())
        };

        assert_eq!(outcome(false, 0, None), (ItemResult::Done, String::new()));
        let (result, error) = outcome(true, 2, None);
        assert_eq!(result, ItemResult::Done);
        assert!(error.contains("2 files"), "{error}");
        let (result, error) = outcome(false, 1, None);
        assert_eq!(result, ItemResult::Skipped);
        assert!(error.contains("1 file "), "{error}");
        let (result, error) = outcome(true, 3, Some("Broken."));
        assert_eq!(result, ItemResult::Failed);
        assert!(error.contains("Broken.") && error.contains("3 files"));
    }

    #[cfg(windows)]
    #[test]
    fn without_admin_rights_the_admin_test_is_refused() {
        use super::run;
        use crate::approve::Place;
        use crate::approve::launch::system_root;
        use crate::target::ADMIN_TEST;

        let whoami = system_root().unwrap().join(r"System32\whoami.exe");
        let groups = std::process::Command::new(whoami)
            .args(["/groups", "/fo", "csv"])
            .output()
            .unwrap();
        assert!(groups.status.success());
        let groups = String::from_utf8_lossy(&groups.stdout).into_owned();
        // The integrity levels of an elevated process and of a Windows service.
        if groups.contains("S-1-16-12288") || groups.contains("S-1-16-16384") {
            println!("skipped: this test runs with admin rights");
            return;
        }

        let report = run(ADMIN_TEST, &Place::Pc, None);

        assert_eq!(report.result, ItemResult::Failed);
        assert!(report.error.unwrap().contains(r"HKLM\SOFTWARE"));
    }
}
