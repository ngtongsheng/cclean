mod approval;
mod apps;
mod build_proof;
mod cache_folders;
mod clean;
mod debloat;
mod explore;
mod installers;
mod memory;
mod optimise;
mod startup;

use std::path::PathBuf;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::debloat::SettingChange;

pub use approval::{Approval, approval};
pub use apps::{APPS, PlannedApp, app_item};
pub use build_proof::BuildFolder;
pub(crate) use clean::{ADMIN_TEST, DeleteOrder, UPDATE_CACHE, tool_cache, update_cache_folder};
pub use clean::{AI_MODELS, LEFTOVERS, OLD_INSTALLERS};
pub use clean::{Source, source};
pub(crate) use debloat::change_item;
pub use debloat::{setting_item, store_app_item};
pub use explore::EXPLORE;
pub(crate) use explore::explore_item;
pub(crate) use installers::{is_old_installer, old_installers};
pub use memory::{MEMORY, memory_item};
pub(crate) use optimise::optimise_item;
pub use optimise::{COMPONENT_CLEANUP, FLUSH_DNS, ICON_CACHE, SYSTEM_FILES, TRIM, is_optimise};
pub use startup::{PlannedStartup, STARTUP, STARTUP_PC, is_startup, startup_item};

/// Something cclean knows how to deal with. It need not be a folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Target {
    pub id: &'static str,
    pub group: Group,
    pub title: &'static str,
    /// One sentence for a person without technical knowledge.
    pub why: &'static str,
    pub effect: Effect,
    pub undo: bool,
    /// Its items run in the copy of cclean with admin rights, by the job in `elevate::jobs`.
    pub admin: bool,
    /// Works only when it is named in `clean` or `plan clean`.
    #[serde(skip)]
    pub hidden: bool,
    /// How `approval` decides for the items of this target.
    #[serde(skip)]
    pub rule: ApprovalRule,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Clean,
    Apps,
    Debloat,
    Startup,
    Optimise,
    Memory,
    Explore,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Effect {
    Reads,
    Changes,
    CannotUndo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalRule {
    Free,
    /// Always ask, for this reason.
    Ask(&'static str),
    /// Free when the newest file of the item is old enough.
    FreeWhenOld,
}

/// One thing found for a target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    pub target: String,
    pub path: PathBuf,
    pub bytes: u64,
    /// Time of the newest file, or `None` when it is unknown. Not part of the JSON.
    #[serde(skip)]
    pub newest: Option<SystemTime>,
    /// `check` keeps quiet about it, and only its exact path takes it. Not part of the JSON.
    #[serde(skip)]
    pub unlisted: bool,
    #[serde(flatten)]
    pub approval: Approval,
    /// Only for the items of `ai-models`.
    #[serde(flatten)]
    pub model: Option<ModelUse>,
    /// Only for the items of `apps`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<PlannedApp>,
    /// Only for autostart entries: stands for the entry as it was found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autostart: Option<String>,
    /// Only for the Windows settings: the values that are to be written, and how they were found.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub change: Vec<SettingChange>,
    /// Only for the Store apps: the full name of the package that is to be removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// Only for what starts at sign-in: the entry and how it is to be switched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup: Option<PlannedStartup>,
}

/// Who uses a model file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelUse {
    /// A running process was started with it; `None` when the processes could not be read.
    pub active: Option<bool>,
    /// Scripts that name the file.
    pub launchers: Vec<PathBuf>,
}

/// Every target, also the hidden ones, in the order it is listed.
pub fn targets() -> impl Iterator<Item = &'static Target> {
    clean::TARGETS
        .iter()
        .chain([&apps::TARGET])
        .chain(&debloat::TARGETS)
        .chain(&startup::TARGETS)
        .chain(&optimise::TARGETS)
        .chain([&memory::TARGET])
        .chain([&explore::TARGET])
}

/// The targets that cclean tells about.
pub fn listed_targets() -> impl Iterator<Item = &'static Target> {
    targets().filter(|target| !target.hidden)
}

/// Whether `id` names a target that needs admin rights.
pub(crate) fn needs_admin(id: &str) -> bool {
    targets().any(|target| target.id == id && target.admin)
}
