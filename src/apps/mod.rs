//! The installed programs.

mod listing;
mod registry;

pub use listing::{Listing, Offer, list_apps, offer};
pub use registry::{AppEntry, AppRegistry, RegistryError, test_key};
