use std::path::{Path, PathBuf};

use super::build_proof::BuildFolder;
use super::cache_folders::{browser_caches, cargo_registry, editor_caches};
use super::{ApprovalRule, Effect, Group, Target};
use crate::recycle_bin::RecycleBin;
use crate::roots::Roots;

/// The one target whose items are chosen one by one, not found as a folder.
pub const AI_MODELS: &str = "ai-models";

/// Its items are files, and `--item` can narrow them.
pub const OLD_INSTALLERS: &str = "old-installers";

/// Folders of apps that cclean removed. Each is named with `--item`.
pub const LEFTOVERS: &str = "leftovers";

/// Proves that admin items work. See `docs/debt.md`.
pub(crate) const ADMIN_TEST: &str = "admin-test";

/// The files that Windows Update downloaded. Only the copy with admin rights deletes them.
pub(crate) const UPDATE_CACHE: &str = "windows-update-cache";

const TEMP_SKIP_CHILD_DIRS: &[&str] = &["claude", "opencode"];

pub(super) const TARGETS: [Target; 24] = [
    Target {
        id: "temp",
        group: Group::Clean,
        title: "Temp files",
        why: "Programs put files here while they work and often forget to delete them.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: "crashdumps",
        group: Group::Clean,
        title: "Crash dumps",
        why: "Windows saves a report here when a program crashes, and only its developers can use it.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: "dxcache",
        group: Group::Clean,
        title: "NVIDIA shader cache",
        why: "The graphics driver keeps prepared graphics here and makes them again when a game or app needs them.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: "npm-cache",
        group: Group::Clean,
        title: "npm cache",
        why: "These are copies of downloaded code packages, and npm downloads them again when needed.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: "browser-cache",
        group: Group::Clean,
        title: "Browser caches",
        why: "Browsers keep copies of web pages and pictures here and load them again when needed, while your logins, history and passwords stay.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: "editor-cache",
        group: Group::Clean,
        title: "Editor caches",
        why: "Code editors keep prepared files and downloaded add-on installers here and make or download them again when needed.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: "pip-cache",
        group: Group::Clean,
        title: "pip cache",
        why: "These are copies of downloaded Python packages, and pip downloads them again when needed.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: "uv-cache",
        group: Group::Clean,
        title: "uv cache",
        why: "These are copies of downloaded Python packages, and uv downloads them again when needed.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: "cargo-registry",
        group: Group::Clean,
        title: "Cargo registry",
        why: "These are copies of downloaded Rust packages, and Cargo downloads them again when needed.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: "agent-browser",
        group: Group::Clean,
        title: "Browser binaries",
        why: "AI agents use this browser to open web pages, and it is downloaded again when needed.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: "huggingface",
        group: Group::Clean,
        title: "HuggingFace cache",
        why: "These are downloaded AI models and data sets, which can be many gigabytes each; models that ai-models lists from here are counted here only.",
        effect: Effect::CannotUndo,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Ask(DOWNLOAD_AGAIN),
    },
    Target {
        id: "torch",
        group: Group::Clean,
        title: "Torch cache",
        why: "These are AI models that the PyTorch software downloaded.",
        effect: Effect::CannotUndo,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Ask(DOWNLOAD_AGAIN),
    },
    Target {
        id: "cargo-target",
        group: Group::Clean,
        title: "Cargo target dirs",
        why: "Rust projects build these files from their source code, and the next build makes them again.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::FreeWhenOld,
    },
    Target {
        id: "node-modules",
        group: Group::Clean,
        title: "node_modules dirs",
        why: "JavaScript projects download these code packages, and installing the project again brings them back.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::FreeWhenOld,
    },
    Target {
        id: "next-build",
        group: Group::Clean,
        title: "Next.js build dirs",
        why: "Next.js projects build these files from their source code, and the next build makes them again.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::FreeWhenOld,
    },
    Target {
        id: "python-venv",
        group: Group::Clean,
        title: "Python environments",
        why: "Python projects keep their downloaded packages here, and installing the project again brings them back.",
        effect: Effect::CannotUndo,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Ask(INSTALL_AGAIN),
    },
    Target {
        id: "build-output",
        group: Group::Clean,
        title: "Build output dirs",
        why: "Projects put the result of a build in these dist and build folders, and building the project again brings them back.",
        effect: Effect::CannotUndo,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Ask(BUILD_AGAIN),
    },
    Target {
        id: OLD_INSTALLERS,
        group: Group::Clean,
        title: "Old installers",
        why: "These are setup files in Downloads that are 30 days old or more, and the programs they installed stay.",
        effect: Effect::CannotUndo,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Ask(INSTALLER_GONE),
    },
    Target {
        id: "recycle-bin",
        group: Group::Clean,
        title: "Recycle Bin",
        why: "Windows keeps what you deleted here, on all drives, until the bin is emptied.",
        effect: Effect::CannotUndo,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Ask(BIN_EMPTIED),
    },
    Target {
        id: UPDATE_CACHE,
        group: Group::Clean,
        title: "Windows Update cache",
        why: "Windows keeps the update files that it downloaded here, also after the updates are installed.",
        effect: Effect::CannotUndo,
        undo: false,
        admin: true,
        hidden: false,
        rule: ApprovalRule::Ask(UPDATES_AGAIN),
    },
    Target {
        id: "pnpm-store",
        group: Group::Clean,
        title: "pnpm store",
        why: "These are copies of code packages that pnpm shares between projects and downloads again when needed.",
        effect: Effect::Changes,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Free,
    },
    Target {
        id: AI_MODELS,
        group: Group::Clean,
        title: "AI models",
        why: "AI model files on this PC that you pick one by one; those in the HuggingFace and Torch caches are counted there, not twice.",
        effect: Effect::CannotUndo,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Ask(MODEL_GONE),
    },
    Target {
        id: LEFTOVERS,
        group: Group::Clean,
        title: "Leftovers of removed apps",
        why: "These folders stayed behind when cclean removed an app, and you pick them one by one.",
        effect: Effect::CannotUndo,
        undo: false,
        admin: false,
        hidden: false,
        rule: ApprovalRule::Ask(SETTINGS_GONE),
    },
    Target {
        id: ADMIN_TEST,
        group: Group::Clean,
        title: "Admin rights test",
        why: "This opens a part of the Windows registry that needs admin rights and changes nothing.",
        effect: Effect::Reads,
        undo: false,
        admin: true,
        hidden: true,
        rule: ApprovalRule::Ask("It asks Windows for admin rights and changes nothing."),
    },
];

const MODEL_GONE: &str = "A model is deleted for good, and getting it back means a large download.";

const SETTINGS_GONE: &str = "It can hold settings and files of an app that was removed, and nothing in it can be brought back.";

const INSTALLER_GONE: &str =
    "It is deleted for good. The program that it installed stays installed.";

const BIN_EMPTIED: &str =
    "You may still want something in it back, and nothing in it can be brought back afterwards.";

const UPDATES_AGAIN: &str = "It needs admin rights, and Windows downloads the files again for an update that is not installed yet.";

const INSTALL_AGAIN: &str = "The project does not run without it until you install the project again, which brings it back.";

const BUILD_AGAIN: &str =
    "You may still use this build, and only building the project again brings it back.";

const DOWNLOAD_AGAIN: &str =
    "A program may still use these files, and getting them back means a large download.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Root {
        path: PathBuf,
        skip_child_dirs: &'static [&'static str],
    },
    Nested {
        roots: Vec<PathBuf>,
        kind: BuildFolder,
    },
    /// Several folders, each its own item: those that are there now.
    Folders {
        paths: Vec<PathBuf>,
        /// How many places could not be looked into.
        unreadable_dirs: u64,
    },
    /// The old installers directly in this folder, each file its own item.
    Installers { folder: PathBuf },
    /// What removed apps left behind, each folder its own item.
    Leftovers,
    /// What is in the Recycle Bin, as one item. An empty bin gives none.
    RecycleBin { bin: RecycleBin },
    /// Not a folder, so it takes no space and is always there.
    Thing { name: &'static str },
}

/// A cache whose tool trusts what it finds in it, so it is left alone while the tool runs and
/// deleted in an order that never leaves a broken part looking whole.
pub(crate) struct ToolCache {
    /// The programs that work in it, without `.exe`.
    pub programs: &'static [&'static str],
    pub order: DeleteOrder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeleteOrder {
    /// The file with this name says that its folder is complete. It goes before the rest of the
    /// folder, and when it stays, the folder stays.
    MarkFirst(&'static str),
    /// Everything else in the cache can point into the folders whose names start like this. They
    /// go last, and only when nothing else is left.
    StoreLast(&'static str),
}

pub(crate) fn tool_cache(target: &Target) -> Option<ToolCache> {
    match target.id {
        "uv-cache" => Some(ToolCache {
            programs: &["uv", "uvx"],
            order: DeleteOrder::StoreLast("archive-v"),
        }),
        "cargo-registry" => Some(ToolCache {
            programs: &["cargo", "rustc"],
            order: DeleteOrder::MarkFirst(".cargo-ok"),
        }),
        _ => None,
    }
}

/// Where Windows Update keeps its downloads, below the Windows folder.
pub(crate) fn update_cache_folder(windows: &Path) -> PathBuf {
    windows.join("SoftwareDistribution").join("Download")
}

fn dev_search_roots(roots: &Roots) -> Vec<PathBuf> {
    vec![
        roots.user_profile.join("projects"),
        roots.user_profile.join("worktrees"),
    ]
}

/// Where the items of a target are, or `None` for a target whose items are chosen one by one.
pub fn source(target: &Target, roots: &Roots) -> Option<Source> {
    let local = &roots.local_appdata;
    let profile = &roots.user_profile;
    match target.id {
        "temp" => Some(Source::Root {
            path: local.join("Temp"),
            skip_child_dirs: TEMP_SKIP_CHILD_DIRS,
        }),
        "crashdumps" => Some(Source::Root {
            path: local.join("CrashDumps"),
            skip_child_dirs: &[],
        }),
        "dxcache" => Some(Source::Root {
            path: local.join("NVIDIA").join("DXCache"),
            skip_child_dirs: &[],
        }),
        "npm-cache" => Some(Source::Root {
            path: local.join("npm-cache"),
            skip_child_dirs: &[],
        }),
        "browser-cache" => Some(browser_caches(local)),
        "editor-cache" => Some(editor_caches(&roots.roaming_appdata)),
        "pip-cache" => Some(Source::Root {
            path: local.join("pip").join("cache"),
            skip_child_dirs: &[],
        }),
        "uv-cache" => Some(Source::Root {
            path: local.join("uv").join("cache"),
            skip_child_dirs: &[],
        }),
        "cargo-registry" => Some(cargo_registry(profile)),
        "agent-browser" => Some(Source::Root {
            path: profile.join(".agent-browser"),
            skip_child_dirs: &[],
        }),
        "huggingface" => Some(Source::Root {
            path: profile.join(".cache").join("huggingface"),
            skip_child_dirs: &[],
        }),
        "torch" => Some(Source::Root {
            path: profile.join(".cache").join("torch"),
            skip_child_dirs: &[],
        }),
        "pnpm-store" => Some(Source::Root {
            path: local.join("pnpm").join("store"),
            skip_child_dirs: &[],
        }),
        OLD_INSTALLERS => Some(Source::Installers {
            folder: roots.downloads.clone(),
        }),
        LEFTOVERS => Some(Source::Leftovers),
        "recycle-bin" => Some(Source::RecycleBin {
            bin: roots.recycle_bin.clone(),
        }),
        // Without a Windows folder there is no item.
        UPDATE_CACHE => Some(Source::Folders {
            paths: roots
                .windows
                .iter()
                .map(|path| update_cache_folder(path))
                .collect(),
            unreadable_dirs: 0,
        }),
        "cargo-target" => Some(Source::Nested {
            roots: dev_search_roots(roots),
            kind: BuildFolder::CargoTarget,
        }),
        "node-modules" => Some(Source::Nested {
            roots: dev_search_roots(roots),
            kind: BuildFolder::NodeModules,
        }),
        "next-build" => Some(Source::Nested {
            roots: dev_search_roots(roots),
            kind: BuildFolder::Next,
        }),
        "python-venv" => Some(Source::Nested {
            roots: dev_search_roots(roots),
            kind: BuildFolder::PythonVenv,
        }),
        "build-output" => Some(Source::Nested {
            roots: dev_search_roots(roots),
            kind: BuildFolder::Output,
        }),
        ADMIN_TEST => Some(Source::Thing {
            name: r"HKLM\SOFTWARE",
        }),
        _ => None,
    }
}
