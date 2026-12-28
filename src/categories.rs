use std::env;
use std::ffi::OsStr;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Safe,
    Ask,
    Dev,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Category {
    pub id: &'static str,
    pub title: &'static str,
    pub kind: Kind,
}

impl Category {
    pub const fn new(id: &'static str, title: &'static str, kind: Kind) -> Self {
        Self { id, title, kind }
    }
}

const CARGO_TARGET_DIR: &str = "target";

pub const TEMP_SKIP_CHILD_DIRS: &[&str] = &["claude", "opencode"];

pub const CATEGORIES: [Category; 10] = [
    Category::new("temp", "Temp files", Kind::Safe),
    Category::new("crashdumps", "Crash dumps", Kind::Safe),
    Category::new("dxcache", "NVIDIA shader cache", Kind::Safe),
    Category::new("npm-cache", "npm cache", Kind::Safe),
    Category::new("agent-browser", "Browser binaries", Kind::Safe),
    Category::new("huggingface", "HuggingFace cache", Kind::Ask),
    Category::new("torch", "Torch cache", Kind::Ask),
    Category::new("cargo-target", "Cargo target dirs", Kind::Dev),
    Category::new("node-modules", "node_modules dirs", Kind::Dev),
    Category::new("pnpm-store", "pnpm store", Kind::Dev),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roots {
    pub local_appdata: PathBuf,
    pub user_profile: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingEnvVar {
    pub name: &'static str,
}

impl fmt::Display for MissingEnvVar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "environment variable {} is not set", self.name)
    }
}

impl std::error::Error for MissingEnvVar {}

impl Roots {
    pub fn from_env() -> Result<Self, MissingEnvVar> {
        let local_appdata = env::var_os("LOCALAPPDATA").ok_or(MissingEnvVar {
            name: "LOCALAPPDATA",
        })?;
        let user_profile = env::var_os("USERPROFILE").ok_or(MissingEnvVar {
            name: "USERPROFILE",
        })?;
        Ok(Self {
            local_appdata: PathBuf::from(local_appdata),
            user_profile: PathBuf::from(user_profile),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Root {
        path: PathBuf,
        skip_child_dirs: &'static [&'static str],
    },
    Nested {
        roots: Vec<PathBuf>,
        dir_name: &'static str,
    },
}

/// Whether the directory at `path` is one a nested category may delete. A folder that is only
/// named `target` can hold source files, so it also needs proof that Cargo made it.
pub(crate) fn is_nested_match(dir_name: &str, path: &Path) -> bool {
    path.file_name() == Some(OsStr::new(dir_name))
        && (dir_name != CARGO_TARGET_DIR || is_cargo_output(path))
}

fn is_cargo_output(path: &Path) -> bool {
    path.parent()
        .is_some_and(|parent| parent.join("Cargo.toml").is_file())
        || path.join("CACHEDIR.TAG").is_file()
        || path.join(".rustc_info.json").is_file()
}

fn dev_search_roots(roots: &Roots) -> Vec<PathBuf> {
    vec![
        roots.user_profile.join("projects"),
        roots.user_profile.join("worktrees"),
    ]
}

pub fn source(category: &Category, roots: &Roots) -> Option<Source> {
    let local = &roots.local_appdata;
    let profile = &roots.user_profile;
    match category.id {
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
        "cargo-target" => Some(Source::Nested {
            roots: dev_search_roots(roots),
            dir_name: CARGO_TARGET_DIR,
        }),
        "node-modules" => Some(Source::Nested {
            roots: dev_search_roots(roots),
            dir_name: "node_modules",
        }),
        _ => None,
    }
}
