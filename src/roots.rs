use std::env;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::approve::Place;
use crate::approve::launch::system_root;
use crate::apps::{AppRegistry, test_key};
use crate::debloat::SettingsRegistry;
use crate::models::{ProcessList, running_model_paths};
use crate::recycle_bin::RecycleBin;
use crate::state::StateFolder;

#[derive(Debug, Clone)]
pub struct Roots {
    pub local_appdata: PathBuf,
    pub roaming_appdata: PathBuf,
    pub user_profile: PathBuf,
    /// Can be moved on a real PC, see `locate_folders`.
    pub downloads: PathBuf,
    /// None until `locate_folders` knows where cclean runs.
    pub recycle_bin: RecycleBin,
    /// The Windows folder. None until `locate_folders` knows where cclean runs.
    pub windows: Option<PathBuf>,
    /// Where apps keep files for all users. None until `locate_folders` knows where cclean runs.
    pub program_data: Option<PathBuf>,
    /// The plans and runs of cclean, which name the apps that it removed. None until
    /// `locate_folders` knows where cclean runs.
    pub state: Option<StateFolder>,
    /// Which models running programs use.
    pub processes: ProcessList,
    /// `None` until `locate_folders` knows where cclean runs.
    pub apps: AppRegistry,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingEnvVar {
    pub name: &'static str,
}

impl fmt::Display for MissingEnvVar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "environment variable {} is not set", self.name)
    }
}

impl std::error::Error for MissingEnvVar {}

impl Roots {
    pub fn from_env() -> Result<Self, MissingEnvVar> {
        let local_appdata = env::var_os("LOCALAPPDATA").ok_or(MissingEnvVar {
            name: "LOCALAPPDATA",
        })?;
        let roaming_appdata = env::var_os("APPDATA").ok_or(MissingEnvVar { name: "APPDATA" })?;
        let user_profile = env::var_os("USERPROFILE").ok_or(MissingEnvVar {
            name: "USERPROFILE",
        })?;
        let user_profile = PathBuf::from(user_profile);
        Ok(Self {
            local_appdata: PathBuf::from(local_appdata),
            roaming_appdata: PathBuf::from(roaming_appdata),
            downloads: user_profile.join("Downloads"),
            user_profile,
            recycle_bin: RecycleBin::None,
            windows: None,
            program_data: None,
            state: None,
            processes: running_model_paths,
            apps: AppRegistry::None,
        })
    }

    /// The settings are in the same place as the installed apps: the real keys, the test key,
    /// or none.
    pub fn settings(&self) -> SettingsRegistry {
        match &self.apps {
            AppRegistry::None => SettingsRegistry::None,
            AppRegistry::Pc => SettingsRegistry::Pc,
            AppRegistry::TestKey(key) => SettingsRegistry::TestKey(key.clone()),
        }
    }

    /// Fills in the folders that depend on where cclean runs. Only on the real PC is Windows
    /// asked: its answer does not follow the environment, so a test would reach real folders.
    pub fn locate_folders(&mut self, place: &Place) {
        match place {
            Place::Pc => {
                self.recycle_bin = RecycleBin::Pc;
                self.windows = system_root().ok();
                self.program_data = common_app_data();
                self.state = Some(StateFolder::from_env(self));
                self.apps = AppRegistry::Pc;
                if let Some(downloads) = moved_downloads(&self.user_profile) {
                    self.downloads = downloads;
                }
            }
            Place::TestHome(home) => {
                self.recycle_bin = RecycleBin::Folder(home.join("RecycleBin"));
                self.windows = Some(home.join("Windows"));
                self.program_data = Some(home.join("ProgramData"));
                self.state = Some(StateFolder::new(home));
                self.apps = AppRegistry::TestKey(test_key(home));
            }
            Place::MovedState => {
                self.recycle_bin = RecycleBin::None;
                self.windows = None;
                self.program_data = None;
                self.state = None;
                self.apps = AppRegistry::None;
            }
        }
    }
}

/// The environment is no source for it: the copy with admin rights reads the Startup folder in it.
#[cfg(windows)]
fn common_app_data() -> Option<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    const FOLDERS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders";
    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(FOLDERS)
        .and_then(|key| key.get_value::<String, _>("Common AppData"))
        .ok()
        .map(PathBuf::from)
}

#[cfg(not(windows))]
fn common_app_data() -> Option<PathBuf> {
    None
}

/// Where the registry says that Downloads is.
#[cfg(windows)]
fn moved_downloads(user_profile: &Path) -> Option<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    const FOLDERS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";
    const DOWNLOADS: &str = "{374DE290-123F-4565-9164-39C4925E467B}";
    let value: String = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(FOLDERS)
        .and_then(|key| key.get_value(DOWNLOADS))
        .ok()?;
    expand_folder(&value, user_profile)
}

#[cfg(not(windows))]
fn moved_downloads(_user_profile: &Path) -> Option<PathBuf> {
    None
}

/// `value` with `%USERPROFILE%` filled in, or `None` when that gives no full path.
#[cfg(any(windows, test))]
fn expand_folder(value: &str, user_profile: &Path) -> Option<PathBuf> {
    const PROFILE: &str = "%USERPROFILE%";
    let path = match value.get(..PROFILE.len()) {
        Some(start) if start.eq_ignore_ascii_case(PROFILE) => {
            let rest = value[PROFILE.len()..].trim_start_matches(['\\', '/']);
            user_profile.join(rest)
        }
        _ => PathBuf::from(value),
    };
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use std::env;

    use super::expand_folder;

    #[test]
    fn fills_in_the_profile_and_refuses_what_is_no_full_path() {
        let profile = env::temp_dir();
        let expand = |value| expand_folder(value, &profile);

        assert_eq!(
            expand("%UserProfile%/Downloads"),
            Some(profile.join("Downloads"))
        );
        let elsewhere = profile.join("elsewhere");
        assert_eq!(expand(elsewhere.to_str().unwrap()), Some(elsewhere.clone()));
        assert_eq!(expand("%OneDrive%/Downloads"), None);
        assert_eq!(expand(""), None);
    }
}
