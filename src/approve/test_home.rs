//! Where cclean runs. A test home answers questions from a file, so nothing real may be in it.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::roots::Roots;
use crate::state::cclean_home;

/// Decided once at the start of a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The PC of the owner: a window may open and Windows may be asked for admin rights.
    Pc,
    /// Everything lies in this folder: stand-ins are used, no window opens, nothing is elevated.
    TestHome(PathBuf),
    /// `CCLEAN_HOME` is set, but this is no test home: no stand-ins, no window, no elevation.
    MovedState,
}

impl Place {
    pub fn from_env(roots: &Roots) -> Self {
        let appdata = env::var_os("APPDATA").map(PathBuf::from);
        Self::of(cclean_home().as_deref(), roots, appdata.as_deref())
    }

    /// `home` is the folder that `CCLEAN_HOME` names. Real paths are compared, so a short name
    /// or a link does not count as inside, and a folder that does not exist is not inside.
    pub fn of(home: Option<&Path>, roots: &Roots, appdata: Option<&Path>) -> Self {
        let Some(home) = home else {
            return Self::Pc;
        };
        let folders = [
            Some(roots.user_profile.as_path()),
            Some(roots.local_appdata.as_path()),
            appdata,
        ];
        match fs::canonicalize(home) {
            Ok(home) if folders.iter().all(|f| lies_in(&home, *f)) && holds_nothing_real(&home) => {
                Self::TestHome(home)
            }
            _ => Self::MovedState,
        }
    }
}

fn lies_in(home: &Path, folder: Option<&Path>) -> bool {
    folder
        .and_then(|folder| fs::canonicalize(folder).ok())
        .is_some_and(|folder| folder.starts_with(home))
}

/// `CCLEAN_HOME` set to the real profile, or to a folder around it, holds all three folders
/// too. Unknown profiles count as real ones.
fn holds_nothing_real(home: &Path) -> bool {
    let real: Vec<PathBuf> = windows_profiles()
        .iter()
        .flat_map(|profile| {
            let appdata = profile.join("AppData");
            [
                profile.clone(),
                appdata.join("Local"),
                appdata.join("Roaming"),
            ]
        })
        // Windows also lists profiles that are gone and those of its own services.
        .filter_map(|folder| fs::canonicalize(folder).ok())
        .collect();
    !real.is_empty() && !real.iter().any(|folder| folder.starts_with(home))
}

/// The profile folders that Windows knows. The environment is no source for them: a caller can
/// set it.
#[cfg(windows)]
fn windows_profiles() -> Vec<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    const PROFILE_LIST: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList";
    let Ok(list) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(PROFILE_LIST) else {
        return Vec::new();
    };
    list.enum_keys()
        .flatten()
        .filter_map(|user| list.open_subkey(user).ok())
        .filter_map(|user| user.get_value::<String, _>("ProfileImagePath").ok())
        .map(PathBuf::from)
        .collect()
}

#[cfg(not(windows))]
fn windows_profiles() -> Vec<PathBuf> {
    Vec::new()
}
