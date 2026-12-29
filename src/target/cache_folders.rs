//! The cache folders of browsers, editors and Cargo. Only the names listed here count: what else
//! is beside them, such as logins, history and website storage, is never touched.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::Source;
use crate::scan::is_link;

/// Chromium browsers, by the folder that holds their profiles, below local app data.
const CHROMIUM_BROWSERS: &[&[&str]] = &[
    &["Google", "Chrome", "User Data"],
    &["Microsoft", "Edge", "User Data"],
    &["BraveSoftware", "Brave-Browser", "User Data"],
    &["Vivaldi", "User Data"],
    &["Chromium", "User Data"],
];

/// Caches that all profiles of a Chromium browser share.
const CHROMIUM_SHARED: &[&str] = &[
    "ShaderCache",
    "GrShaderCache",
    "GraphiteDawnCache",
    "GPUPersistentCache",
];

const CHROMIUM_PROFILE: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
];

/// Firefox browsers, by the folder that holds their profiles, below local app data.
const FIREFOX_BROWSERS: &[&[&str]] = &[&["Mozilla", "Firefox", "Profiles"], &["zen", "Profiles"]];

const FIREFOX_PROFILE: &[&str] = &["cache2", "startupCache"];

/// The VS Code family, by folder below roaming app data.
const EDITORS: &[&str] = &["Code", "Code - Insiders", "VSCodium", "Cursor", "Windsurf"];

const EDITOR_CACHES: &[&str] = &[
    "Cache",
    "CachedData",
    "CachedExtensionVSIXs",
    "Code Cache",
    "GPUCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
];

/// Downloaded packages and their unpacked files. The index and `git` stay.
const CARGO_REGISTRY: &[&str] = &["cache", "src"];

/// The cache folders that are there now. A link or junction on the way to one is passed over.
#[derive(Default)]
struct Listing {
    paths: Vec<PathBuf>,
    unreadable_dirs: u64,
}

impl Listing {
    /// The folder that `names` lead to from `base`, when every step is a real folder.
    fn folder(&mut self, base: &Path, names: &[&str]) -> Option<PathBuf> {
        let mut path = base.to_path_buf();
        for name in names {
            path.push(name);
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() && !is_link(&meta) => {}
                Ok(_) => return None,
                Err(err) if err.kind() == ErrorKind::NotFound => return None,
                Err(_) => {
                    self.unreadable_dirs += 1;
                    return None;
                }
            }
        }
        Some(path)
    }

    fn add(&mut self, base: &Path, names: &[&str]) {
        for name in names {
            if let Some(path) = self.folder(base, &[name]) {
                self.paths.push(path);
            }
        }
    }

    /// The real folders directly in `dir`.
    fn children(&mut self, dir: &Path) -> Vec<String> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(err) => {
                self.unreadable_dirs += u64::from(err.kind() != ErrorKind::NotFound);
                return Vec::new();
            }
        };
        let mut names = Vec::new();
        for entry in entries {
            // A name that is not Unicode is no profile folder of a browser.
            match entry.map(|entry| entry.file_name().into_string()) {
                Ok(Ok(name)) if self.folder(dir, &[&name]).is_some() => names.push(name),
                Ok(_) => {}
                Err(_) => self.unreadable_dirs += 1,
            }
        }
        names
    }

    fn into_source(self) -> Source {
        Source::Folders {
            paths: self.paths,
            unreadable_dirs: self.unreadable_dirs,
        }
    }
}

fn is_chromium_profile(name: &str) -> bool {
    name == "Default" || name == "Guest Profile" || name.starts_with("Profile ")
}

pub(super) fn browser_caches(local_appdata: &Path) -> Source {
    let mut listing = Listing::default();
    for browser in CHROMIUM_BROWSERS {
        let Some(user_data) = listing.folder(local_appdata, browser) else {
            continue;
        };
        listing.add(&user_data, CHROMIUM_SHARED);
        for name in listing.children(&user_data) {
            if is_chromium_profile(&name) {
                listing.add(&user_data.join(name), CHROMIUM_PROFILE);
            }
        }
    }
    for browser in FIREFOX_BROWSERS {
        let Some(profiles) = listing.folder(local_appdata, browser) else {
            continue;
        };
        for name in listing.children(&profiles) {
            listing.add(&profiles.join(name), FIREFOX_PROFILE);
        }
    }
    listing.into_source()
}

pub(super) fn editor_caches(roaming_appdata: &Path) -> Source {
    let mut listing = Listing::default();
    for editor in EDITORS {
        if let Some(folder) = listing.folder(roaming_appdata, &[editor]) {
            listing.add(&folder, EDITOR_CACHES);
        }
    }
    listing.into_source()
}

pub(super) fn cargo_registry(user_profile: &Path) -> Source {
    let mut listing = Listing::default();
    if let Some(registry) = listing.folder(user_profile, &[".cargo", "registry"]) {
        listing.add(&registry, CARGO_REGISTRY);
    }
    listing.into_source()
}
