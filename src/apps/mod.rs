//! The installed programs.

mod autostart;
mod autostart_restore;
mod command;
mod folder;
mod leftovers;
mod listing;
mod registry;
mod uninstall;

pub use autostart::{AutostartCopy, RunValueType, is_autostart_entry};
pub(crate) use autostart::{read_autostart, remove_autostart};
pub(crate) use autostart_restore::{Spot, look_at_autostart, restore_autostart};
pub use command::{UninstallCommand, uninstall_command};
pub(crate) use folder::{own_folder, uninstaller_folder};
pub(crate) use leftovers::leftovers;
pub use listing::{Listing, Offer, list_apps, offer};
pub use registry::{AppEntry, AppRegistry, RegistryError, test_key};
pub(crate) use uninstall::write_down;
pub use uninstall::{Patience, Removal, StillInstalled, uninstall};
