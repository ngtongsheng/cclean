//! The one way tests build `Roots` by hand, so that a new folder is added here only.

use std::path::PathBuf;

use cclean::{AppRegistry, RecycleBin, Roots};

/// Roaming app data lies beside local app data, as `AppData`.
pub fn roots(local_appdata: PathBuf, user_profile: PathBuf) -> Roots {
    Roots {
        roaming_appdata: local_appdata.with_file_name("AppData"),
        local_appdata,
        downloads: user_profile.join("Downloads"),
        user_profile,
        recycle_bin: RecycleBin::None,
        windows: None,
        program_data: None,
        state: None,
        processes: cclean::running_model_paths,
        apps: AppRegistry::None,
    }
}
