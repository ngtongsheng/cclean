//! What each admin target does. A job takes no path, command or registry key from a plan, an
//! argument or a file: each is written here or read from a place that only an admin can change.
//! It gets the time of the plan, which can only keep files. An undo also gets the old values of a
//! setting from the plan: one is written only to the compiled key and name that it is for, when it
//! is one of the compiled old values and the setting still has the value that cclean wrote. What
//! `startup-pc` takes from the plan is in `startup.rs`.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::SystemTime;

use super::startup::{Wanted, switch_entries};
use super::{JobReport, repairs, update_cache};
use crate::approve::Place;
use crate::debloat::{
    Setting, SettingChange, SettingsRegistry, put_back, setting, turn_off_as_admin,
};
use crate::history::ItemResult;
use crate::roots::Roots;
use crate::target::{ADMIN_TEST, COMPONENT_CLEANUP, STARTUP_PC, SYSTEM_FILES, TRIM, UPDATE_CACHE};

/// The error of a job is a sentence that says what went wrong.
enum Job {
    /// Works on the real PC only; in a test home a file answers for it.
    OnPc(fn(Option<SystemTime>) -> Result<Cleared, String>),
    /// Has its own keys in a test home, so it works there too.
    ChangeSetting(&'static Setting),
    /// Works on the test key and the task list of a test home, so it works there too.
    SwitchStartup,
}

/// What the jobs get from the plan that a person said yes to.
pub(super) struct Agreed<'a> {
    /// When the plan was made, `None` when it does not say.
    pub made: Option<SystemTime>,
    /// With it the plan puts these values back.
    pub undo: Option<&'a [SettingChange]>,
    pub startup: &'a [Wanted],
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
    /// What a person should know also when it is done.
    pub note: Option<String>,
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
        let said: Vec<&str> = [&self.failure, &in_use, &self.note]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        (!said.is_empty()).then(|| said.join(" "))
    }
}

/// Every target with `admin` needs one here.
fn job(id: &str) -> Option<Job> {
    match id {
        ADMIN_TEST => Some(Job::OnPc(open_software_key)),
        UPDATE_CACHE => Some(Job::OnPc(update_cache::clear)),
        STARTUP_PC => Some(Job::SwitchStartup),
        TRIM => Some(Job::OnPc(repairs::trim)),
        COMPONENT_CLEANUP => Some(Job::OnPc(repairs::component_cleanup)),
        SYSTEM_FILES => Some(Job::OnPc(repairs::system_files)),
        _ => setting(id)
            .filter(|setting| setting.admin)
            .map(Job::ChangeSetting),
    }
}

/// One report, but for `startup-pc` one for each entry.
pub(super) fn run(id: &str, roots: &Roots, place: &Place, agreed: &Agreed<'_>) -> Vec<JobReport> {
    let undo = agreed.undo;
    let done = match (place, job(id)) {
        (Place::MovedState, _) => Err("CCLEAN_HOME is set, so nothing runs here.".to_owned()),
        (_, None) => Err("cclean has no job for this.".to_owned()),
        (_, Some(Job::OnPc(_))) if undo.is_some() => Err("This cannot be undone.".to_owned()),
        (_, Some(Job::SwitchStartup)) => return switch_entries(roots, agreed.startup),
        (Place::Pc, Some(Job::OnPc(job))) => job(agreed.made),
        (Place::TestHome(home), Some(Job::OnPc(_))) => stand_in(home, id)
            .unwrap_or_else(|| Err(format!("There is no stand-ins/{id}.txt.")))
            .map(|()| Cleared::default()),
        (_, Some(Job::ChangeSetting(setting))) => change_setting(setting, place, undo),
    };
    let (result, freed_bytes, error) = match done {
        Ok(cleared) => (cleared.result(), cleared.freed_bytes, cleared.error()),
        Err(why) => (ItemResult::Failed, 0, Some(why)),
    };
    vec![JobReport {
        target: id.to_owned(),
        digest: None,
        result,
        freed_bytes,
        error,
    }]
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
fn change_setting(
    setting: &'static Setting,
    place: &Place,
    undo: Option<&[SettingChange]>,
) -> Result<Cleared, String> {
    if let Place::TestHome(home) = place
        && let Some(said) = stand_in(home, setting.id)
    {
        said?;
    }
    let registry = SettingsRegistry::at(place);
    match undo {
        Some(old) => put_back(setting, &registry, old),
        None => turn_off_as_admin(setting, &registry),
    }
    .map(|()| Cleared::default())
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
                note: None,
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
        use super::{Agreed, run};
        use crate::approve::Place;
        use crate::approve::launch::system_root;
        use crate::roots::Roots;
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

        let agreed = Agreed {
            made: None,
            undo: None,
            startup: &[],
        };
        let reports = run(ADMIN_TEST, &Roots::from_env().unwrap(), &Place::Pc, &agreed);

        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].result, ItemResult::Failed);
        let error = reports[0].error.as_deref().unwrap();
        assert!(error.contains(r"HKLM\SOFTWARE"));
    }
}
