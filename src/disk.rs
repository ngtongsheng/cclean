use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sysinfo::Disks;

/// Size and free space of one drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Disk {
    pub total: u64,
    pub available: u64,
}

/// A drive that is built in, as `status` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Drive {
    pub path: PathBuf,
    pub total_bytes: u64,
    pub available_bytes: u64,
}

impl Drive {
    /// `C:` for `C:\`.
    pub fn label(&self) -> String {
        self.path
            .to_string_lossy()
            .trim_end_matches('\\')
            .to_owned()
    }
}

/// The fixed drives, or `None` when Windows does not list them.
pub fn fixed_drives() -> Option<Vec<Drive>> {
    let disks = Disks::new_with_refreshed_list().ok()?;
    let mut drives: Vec<Drive> = disks
        .iter()
        .filter(|disk| !disk.is_removable() && disk.total_space() > 0)
        .map(|disk| Drive {
            path: disk.mount_point().to_path_buf(),
            total_bytes: disk.total_space(),
            available_bytes: disk.available_space(),
        })
        .collect();
    drives.sort_by(|a, b| a.path.cmp(&b.path));
    Some(drives)
}

/// The drive that holds `path`, or `None` when Windows does not list it.
pub fn disk_of(path: &Path) -> Option<Disk> {
    let disks = Disks::new_with_refreshed_list().ok()?;
    disks
        .iter()
        .filter(|disk| path.starts_with(disk.mount_point()))
        // A folder can have its own drive mounted in it, and the closest one holds the files.
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map(|disk| Disk {
            total: disk.total_space(),
            available: disk.available_space(),
        })
}
