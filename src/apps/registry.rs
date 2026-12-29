//! Where Windows keeps what is installed. No other file knows these keys.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// Which keys hold the installed programs of this call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppRegistry {
    /// A moved state folder, or cclean does not know yet where it runs.
    None,
    Pc,
    /// Stand-ins below this key of `HKEY_CURRENT_USER`.
    TestKey(String),
}

/// One `Uninstall` key as it is written there.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppEntry {
    /// `user/`, `pc/` or `pc32/` and the name of the key.
    pub id: String,
    pub name: Option<String>,
    pub publisher: Option<String>,
    pub version: Option<String>,
    pub bytes: Option<u64>,
    pub folder: Option<PathBuf>,
    pub uninstall: Option<String>,
    pub quiet_uninstall: Option<String>,
    pub system_component: bool,
    pub no_remove: bool,
    /// The entry names another one that it belongs to.
    pub has_parent: bool,
    pub release_type: Option<String>,
}

impl AppEntry {
    /// The name of the registry key.
    pub fn key(&self) -> &str {
        self.id
            .split_once('/')
            .map_or(self.id.as_str(), |(_, key)| key)
    }
}

#[derive(Debug)]
pub struct RegistryError {
    place: String,
    source: io::Error,
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "could not read the installed apps in {}: {}",
            self.place, self.source
        )
    }
}

impl std::error::Error for RegistryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.source)
    }
}

/// The key of a test home. `home` is its real path, so that one folder gives one key.
pub fn test_key(home: &Path) -> String {
    let path = home.to_string_lossy().to_lowercase();
    let hash: String = Sha256::digest(path.as_bytes())
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!(r"Software\cclean-test\{hash}")
}

#[cfg(windows)]
mod windows {
    use std::io;
    use std::path::PathBuf;

    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::{HKEY, RegKey};

    use super::{AppEntry, AppRegistry, RegistryError};

    const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";

    struct Source {
        prefix: &'static str,
        hive: HKEY,
        path: String,
        view: u32,
    }

    impl AppRegistry {
        /// Every entry of the three places. A missing key has none.
        pub fn entries(&self) -> Result<Vec<AppEntry>, RegistryError> {
            let mut entries = Vec::new();
            for source in sources(self) {
                read(&source, &mut entries).map_err(|error| error_at(&source, error))?;
            }
            Ok(entries)
        }

        /// Whether the entry `id` is still there.
        pub(crate) fn has(&self, id: &str) -> Result<bool, RegistryError> {
            let Some((source, name)) = find_source(self, id) else {
                return Ok(false);
            };
            let path = format!(r"{}\{name}", source.path);
            let key =
                RegKey::predef(source.hive).open_subkey_with_flags(path, KEY_READ | source.view);
            present(key)
                .map(|key| key.is_some())
                .map_err(|error| error_at(&source, error))
        }

        /// Takes one entry out of a test key. The real places are never written.
        pub(crate) fn remove_stand_in(&self, id: &str) -> Result<(), RegistryError> {
            let refused = |why: &str| RegistryError {
                place: id.to_owned(),
                source: io::Error::other(why),
            };
            if !matches!(self, Self::TestKey(_)) {
                return Err(refused("only entries of a test home can be taken out"));
            }
            let (source, name) =
                find_source(self, id).ok_or_else(|| refused("this is no id of an app"))?;
            RegKey::predef(source.hive)
                .delete_subkey_all(format!(r"{}\{name}", source.path))
                .map_err(|error| error_at(&source, error))
        }
    }

    /// The place of `id` and the name of its key. An empty name would be the whole place.
    fn find_source<'a>(registry: &AppRegistry, id: &'a str) -> Option<(Source, &'a str)> {
        let (prefix, name) = id.split_once('/')?;
        if name.is_empty() || name.contains('\\') {
            return None;
        }
        let source = sources(registry)
            .into_iter()
            .find(|source| source.prefix == prefix)?;
        Some((source, name))
    }

    fn error_at(source: &Source, error: io::Error) -> RegistryError {
        RegistryError {
            place: format!("{} ({})", source.path, source.prefix),
            source: error,
        }
    }

    fn sources(registry: &AppRegistry) -> Vec<Source> {
        let source = |prefix, hive, path, view| Source {
            prefix,
            hive,
            path,
            view,
        };
        match registry {
            AppRegistry::None => Vec::new(),
            AppRegistry::Pc => {
                let path = || UNINSTALL.to_owned();
                vec![
                    source("pc", HKEY_LOCAL_MACHINE, path(), KEY_WOW64_64KEY),
                    source("pc32", HKEY_LOCAL_MACHINE, path(), KEY_WOW64_32KEY),
                    source("user", HKEY_CURRENT_USER, path(), 0),
                ]
            }
            AppRegistry::TestKey(key) => ["pc", "pc32", "user"]
                .into_iter()
                .map(|prefix| source(prefix, HKEY_CURRENT_USER, format!(r"{key}\{prefix}"), 0))
                .collect(),
        }
    }

    fn read(source: &Source, entries: &mut Vec<AppEntry>) -> io::Result<()> {
        let flags = KEY_READ | source.view;
        let hive = RegKey::predef(source.hive);
        let Some(list) = present(hive.open_subkey_with_flags(&source.path, flags))? else {
            return Ok(());
        };
        for name in list.enum_keys() {
            let name = name?;
            // An entry can go away while the list is read.
            if let Some(key) = present(list.open_subkey_with_flags(&name, flags))? {
                entries.push(entry(format!("{}/{name}", source.prefix), &key));
            }
        }
        Ok(())
    }

    fn present(key: io::Result<RegKey>) -> io::Result<Option<RegKey>> {
        match key {
            Ok(key) => Ok(Some(key)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn entry(id: String, key: &RegKey) -> AppEntry {
        // A value that is missing or of another type counts as not written.
        let text = |name: &str| {
            let value: String = key.get_value(name).ok()?;
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_owned())
        };
        let number = |name: &str| key.get_value::<u32, _>(name).ok();
        AppEntry {
            id,
            name: text("DisplayName"),
            publisher: text("Publisher"),
            version: text("DisplayVersion"),
            bytes: number("EstimatedSize").map(|kilobytes| u64::from(kilobytes) * 1024),
            folder: text("InstallLocation").and_then(|value| folder(&value)),
            uninstall: text("UninstallString"),
            quiet_uninstall: text("QuietUninstallString"),
            system_component: number("SystemComponent").is_some_and(|value| value != 0),
            no_remove: number("NoRemove").is_some_and(|value| value != 0),
            has_parent: text("ParentKeyName").is_some() || text("ParentDisplayName").is_some(),
            release_type: text("ReleaseType"),
        }
    }

    /// Some installers put the folder in quotes.
    fn folder(value: &str) -> Option<PathBuf> {
        let value = value.trim_matches('"').trim();
        (!value.is_empty()).then(|| PathBuf::from(value))
    }
}

#[cfg(not(windows))]
impl AppRegistry {
    pub fn entries(&self) -> Result<Vec<AppEntry>, RegistryError> {
        Ok(Vec::new())
    }

    pub(crate) fn has(&self, _id: &str) -> Result<bool, RegistryError> {
        Ok(false)
    }

    pub(crate) fn remove_stand_in(&self, id: &str) -> Result<(), RegistryError> {
        Err(RegistryError {
            place: id.to_owned(),
            source: io::ErrorKind::Unsupported.into(),
        })
    }
}
