mod delete;
mod inspect;
mod protect;

pub(crate) use delete::{Deletion, Left, LeftReason, delete_target};
pub(crate) use inspect::{inspect_unused, is_newer};
pub use protect::ProtectedPaths;
