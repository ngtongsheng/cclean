use std::path::Path;

use serde::Serialize;
use sysinfo::Disks;

/// Size and free space of one drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Disk {
    pub total: u64,
    pub available: u64,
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
