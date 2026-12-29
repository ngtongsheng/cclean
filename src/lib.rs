pub mod apply;
mod apply_apps;
mod apply_autostart;
mod apply_debloat;
mod apply_explore;
mod apply_memory;
mod apply_models;
mod apply_optimise;
mod apply_startup;
pub mod approve;
pub mod apps;
pub mod clean;
pub mod debloat;
pub mod disk;
pub mod elevate;
pub mod explore;
pub mod history;
pub mod memory;
pub mod models;
mod optimise;
pub mod plan;
mod recycle_bin;
pub mod roots;
pub mod scan;
pub mod startup;
pub mod state;
pub mod status;
pub mod target;
pub mod undo;

pub use apply::{ApplyError, Consent, Workplace, apply, check_usable, needs_yes};
pub use apply_models::preview_models;
pub use approve::{
    Place, QuestionState, TICKET_VARIABLE, Ticket, Window, WindowLock, decline, hold_window,
    make_ticket, open_window, question_state, take_ticket, waiting_plans,
};
pub use apps::{
    AppEntry, AppRegistry, AutostartCopy, Listing, Offer, Patience, RegistryError, Removal,
    RunValueType, StillInstalled, UninstallCommand, is_autostart_entry, list_apps, offer, test_key,
    uninstall, uninstall_command,
};
pub use clean::ProtectedPaths;
pub use debloat::{
    FoundSetting, FoundStoreApp, Hive, OldValue, Package, Packages, SETTINGS, STORE_APPS, Setting,
    SettingChange, SettingsListing, SettingsRegistry, StoreApp, Topic, Value, list_settings,
    list_store_apps, package_of, setting, store_app,
};
pub use disk::{Disk, Drive, disk_of};
pub use elevate::{CopyError, Order, carry_out};
pub use explore::{
    EntryKind, FolderEntry, FolderSizes, FoundFile, FoundFiles, ParseSizeError, Refusals,
    StartError, find_files, list_folder, parse_size, start_folder,
};
pub use history::{
    ChangedSetting, ChangedStartup, History, ItemResult, RemovedApp, RemovedStoreApp, Run, RunItem,
    RunState, history, read_run,
};
pub use memory::{AppMemory, MemoryList, WSL, WhyNot, list_memory};
pub use models::{
    LauncherUpdate, ModelClean, ModelCleanReport, ModelError, ModelFailure, ModelFile,
    ModelsReport, ProcessError, ProcessList, delete_models, list_models, running_model_paths,
};
pub use optimise::optimise_items;
pub use plan::{Plan, PlanHash, plan_hash, read_plan, save_plan, save_undo_plan};
pub use recycle_bin::{PutIn, RecycleBin, can_take, put_in};
pub use roots::{MissingEnvVar, Roots};
pub use scan::{Findings, Progress, find_items};
pub use startup::{StartupEntry, StartupList, StartupSource, StartupState, list_startup};
pub use state::{StateError, StateFolder};
pub use status::{
    Finding, Health, Kind, Memory, Parts, PhysicalDisk, StartupCount, Status, free_bytes,
    read_status,
};
pub use target::{
    AI_MODELS, APPS, Approval, ApprovalRule, COMPONENT_CLEANUP, EXPLORE, Effect, FLUSH_DNS, Group,
    ICON_CACHE, Item, LEFTOVERS, MEMORY, ModelUse, OLD_INSTALLERS, PlannedApp, PlannedStartup,
    STARTUP, STARTUP_PC, SYSTEM_FILES, Source, TRIM, Target, app_item, approval, is_optimise,
    is_startup, listed_targets, memory_item, setting_item, source, startup_item, store_app_item,
    targets,
};
pub use undo::{NotPutBack, Undo, UndoError, find_undo};
