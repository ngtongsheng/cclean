//! The installed programs.

mod command;
mod folder;
mod leftovers;
mod listing;
mod registry;
mod uninstall;

pub use command::{UninstallCommand, uninstall_command};
pub(crate) use folder::{own_folder, uninstaller_folder};
pub(crate) use leftovers::leftovers;
pub use listing::{Listing, Offer, list_apps, offer};
pub use registry::{AppEntry, AppRegistry, RegistryError, test_key};
pub use uninstall::{Patience, Removal, StillInstalled, uninstall};
