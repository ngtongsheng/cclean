//! What each admin target does. A job takes nothing from a plan, an argument or a file: every path,
//! command and registry key is written here or read from a place that only an admin can change.

use std::fs;

use super::JobReport;
use crate::approve::Place;
use crate::history::ItemResult;
use crate::target::ADMIN_TEST;

/// Returns the bytes it freed, or a sentence that says why it failed.
type Job = fn() -> Result<u64, String>;

/// Every target with `admin` needs one here.
fn job(id: &str) -> Option<Job> {
    match id {
        ADMIN_TEST => Some(open_software_key),
        _ => None,
    }
}

pub(super) fn run(id: &str, place: &Place) -> JobReport {
    let done = match place {
        Place::Pc => job(id).map_or_else(|| Err("cclean has no job for this.".to_owned()), |j| j()),
        Place::TestHome(home) => {
            let stand_in = home.join("stand-ins").join(format!("{id}.txt"));
            match fs::read_to_string(&stand_in) {
                Ok(text) if text.trim() == "done" => Ok(0),
                Ok(text) => Err(text.trim().to_owned()),
                Err(err) => Err(format!("{}: {err}", stand_in.display())),
            }
        }
        Place::MovedState => Err("CCLEAN_HOME is set, so nothing runs here.".to_owned()),
    };
    let (result, freed_bytes, error) = match done {
        Ok(freed_bytes) => (ItemResult::Done, freed_bytes, None),
        Err(why) => (ItemResult::Failed, 0, Some(why)),
    };
    JobReport {
        target: id.to_owned(),
        result,
        freed_bytes,
        error,
    }
}

/// Only an admin can open this key for writing. Nothing is written.
#[cfg(windows)]
fn open_software_key() -> Result<u64, String> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_WRITE};

    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags("SOFTWARE", KEY_WRITE)
        .map(|_| 0)
        .map_err(|err| format!(r"Windows did not open HKLM\SOFTWARE for writing: {err}"))
}

#[cfg(not(windows))]
fn open_software_key() -> Result<u64, String> {
    Err("This works only on Windows.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::job;
    use crate::target::targets;

    #[test]
    fn every_admin_target_has_a_job_and_no_other_has() {
        for target in targets() {
            assert_eq!(job(target.id).is_some(), target.admin, "{}", target.id);
        }
    }

    #[cfg(windows)]
    #[test]
    fn without_admin_rights_the_admin_test_is_refused() {
        use super::run;
        use crate::approve::Place;
        use crate::approve::launch::system_root;
        use crate::history::ItemResult;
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

        let report = run(ADMIN_TEST, &Place::Pc);

        assert_eq!(report.result, ItemResult::Failed);
        assert!(report.error.unwrap().contains(r"HKLM\SOFTWARE"));
    }
}
