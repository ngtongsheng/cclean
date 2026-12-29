//! What cclean never puts in the Recycle Bin for a person who named it, and why. A reason is one or
//! more sentences about the path, which is not named in them. Changes nothing.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use super::{full_path, without_verbatim};
use crate::apps::{AppEntry, TOOL_FOLDERS, holds_shared, is_claimed, uninstaller_folder};
use crate::clean::ProtectedPaths;
use crate::models::list_models;
use crate::recycle_bin::{RecycleBin, can_take, measure, real_path};
use crate::roots::Roots;
use crate::scan::is_link;
use crate::target::{Item, explore_item};

const TAKES_BUILD_FOLDERS: &str = " `cclean clean` takes the build folders in it.";
const TAKES_CACHES: &str = " `cclean clean` takes the caches in it.";
const REMOVES_APPS: &str = " `cclean apps remove <app>` removes an app.";
const DELETES_MODELS: &str = " `cclean clean ai-models --item <path>` deletes a model.";

/// Folders of Windows at the top of a drive.
const OF_WINDOWS: [&str; 2] = ["$Recycle.Bin", "System Volume Information"];

/// What of a zone is refused. A folder that holds the zone always is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// The folder and all that is in it.
    Within,
    /// Only the folder as a whole.
    Itself,
}

/// A file or folder that has to stay.
struct Zone {
    spellings: ProtectedPaths,
    reach: Reach,
    /// Follows "It is", "It lies in" or "It holds".
    what: String,
    /// The command that fits, with a space before it. Can be empty.
    hint: &'static str,
}

impl Zone {
    fn new(path: &Path, reach: Reach, what: impl Into<String>, hint: &'static str) -> Self {
        Self {
            spellings: spellings(path),
            reach,
            what: what.into(),
            hint,
        }
    }
}

/// A path that somebody named, and its real path.
struct Named {
    real: PathBuf,
    spellings: ProtectedPaths,
}

impl Named {
    fn lies_in(&self, folder: &ProtectedPaths) -> bool {
        self.spellings.iter().any(|path| folder.protects(path))
    }

    fn holds(&self, path: &ProtectedPaths) -> bool {
        path.iter().any(|path| self.spellings.protects(path))
    }

    /// The reason of the zone that says most: to be one, then to lie in one, then to hold one.
    fn refused_by(&self, zones: &[Zone]) -> Option<String> {
        let reason = |zone: &Zone| {
            let (order, verb) = match (self.lies_in(&zone.spellings), self.holds(&zone.spellings)) {
                (true, true) => (0, "is"),
                (true, false) if zone.reach == Reach::Within => (1, "lies in"),
                (false, true) => (2, "holds"),
                _ => return None,
            };
            Some((order, format!("It {verb} {}.{}", zone.what, zone.hint)))
        };
        zones
            .iter()
            .filter_map(reason)
            .min_by_key(|(order, _)| *order)
            .map(|(_, reason)| reason)
    }
}

/// The rules, with the installed apps as they are now.
pub struct Refusals<'a> {
    roots: &'a Roots,
    /// Why nothing at all may go.
    nothing_goes: Option<String>,
    zones: Vec<Zone>,
    apps: Vec<AppEntry>,
    /// The folder with the profiles of all users, and the folders that are not another user's.
    profiles: Option<ProtectedPaths>,
    own_folders: ProtectedPaths,
    ai: ProtectedPaths,
    /// Read when a path passed all that is quick.
    models: OnceLock<Result<Vec<Zone>, String>>,
}

impl<'a> Refusals<'a> {
    /// `program` is the full path of cclean.
    pub fn read(roots: &'a Roots, protected: &ProtectedPaths, program: &Path) -> Self {
        let mut nothing_goes = (roots.recycle_bin == RecycleBin::None)
            .then(|| "CCLEAN_HOME is set, so nothing goes to the Recycle Bin here.".to_owned());
        let apps = roots.apps.entries().unwrap_or_else(|err| {
            nothing_goes.get_or_insert(format!(
                "The installed apps could not be read, so nothing goes to the Recycle Bin: {err}."
            ));
            Vec::new()
        });
        let mut zones = zones(roots, protected, program);
        zones.extend(app_zones(&apps, roots, protected));

        let profile = &roots.user_profile;
        let mut own_folders = vec![profile, &roots.local_appdata, &roots.roaming_appdata];
        own_folders.extend(&roots.program_data);
        Self {
            nothing_goes,
            zones,
            apps,
            // Without a folder between the drive and the profile, the whole drive would count.
            profiles: profile
                .parent()
                .filter(|folder| folder.parent().is_some())
                .map(spellings),
            own_folders: ProtectedPaths::new(
                own_folders
                    .into_iter()
                    .flat_map(|folder| both_spellings(folder))
                    .collect(),
            ),
            ai: spellings(&profile.join("ai")),
            models: OnceLock::new(),
            roots,
        }
    }

    /// The reason that the path alone gives, for a list. `None` is no promise: `check` also looks
    /// at what is in a folder.
    pub fn why_not(&self, path: &Path) -> Option<String> {
        self.look_at(path).err()
    }

    /// Whether `path` may go to the bin now and the bin takes it. Gives its size, or the reason
    /// against it.
    pub fn check(&self, path: &Path) -> Result<u64, String> {
        let named = self.look_at(path)?;
        let models = self.models.get_or_init(|| model_zones(self.roots));
        if let Some(reason) = named.refused_by(models.as_ref().map_err(String::clone)?) {
            return Err(reason);
        }
        if is_claimed(&named.real, &self.apps, self.roots) {
            return Err(format!(
                "It holds a part of an installed app.{REMOVES_APPS}"
            ));
        }
        let contents = measure(&named.real, |path| {
            if is_git(path) {
                Some(format!("It holds a git repository: {}.", path.display()))
            } else if self.is_ai_program(path) {
                Some(format!(
                    "It holds a program of your AI folder: {}.",
                    path.display()
                ))
            } else {
                None
            }
        })?;
        let bin = &self.roots.recycle_bin;
        can_take(bin, &named.real, contents.bytes, contents.longest_path)?;
        Ok(contents.bytes)
    }

    /// The items that move what a person named, each as its real path. Of two paths where one lies
    /// in the other only the outer one stays. One refusal is an error for all of them, with the
    /// path in it.
    pub fn items(&self, named: &[PathBuf]) -> Result<Vec<Item>, String> {
        let mut paths: Vec<PathBuf> = Vec::new();
        for name in named {
            let refused = |reason| format!("\"{}\": {reason}", name.display());
            let real = self.resolve(name).map_err(refused)?;
            if paths.iter().any(|outer| real.starts_with(outer)) {
                continue;
            }
            paths.retain(|inner| !inner.starts_with(&real));
            paths.push(real);
        }
        paths
            .into_iter()
            .map(|path| match self.check(&path) {
                Ok(bytes) => Ok(explore_item(path, bytes)),
                Err(reason) => Err(format!("\"{}\": {reason}", path.display())),
            })
            .collect()
    }

    fn resolve(&self, name: &Path) -> Result<PathBuf, String> {
        if name.to_string_lossy().contains(['*', '?']) {
            return Err("Wildcards are not allowed. Name each file or folder.".to_owned());
        }
        if has_other_name(name) {
            return Err(OTHER_NAME.to_owned());
        }
        let path = full_path(name).map_err(|err| format!("It is no path: {err}"))?;
        if let Err(err) = fs::symlink_metadata(&path)
            && matches!(
                err.kind(),
                ErrorKind::NotFound | ErrorKind::NotADirectory | ErrorKind::InvalidFilename
            )
        {
            return Err("It does not exist.".to_owned());
        }
        Ok(self.look_at(&path)?.real)
    }

    fn look_at(&self, path: &Path) -> Result<Named, String> {
        if let Some(reason) = &self.nothing_goes {
            return Err(reason.clone());
        }
        if !path.is_absolute() {
            return Err("It is no full path.".to_owned());
        }
        if has_other_name(path) {
            return Err(OTHER_NAME.to_owned());
        }
        let real = real_path(path)?;
        let is_a_link = |folder: &&Path| fs::symlink_metadata(folder).is_ok_and(|m| is_link(&m));
        if let Some(link) = path.ancestors().skip(1).find(is_a_link) {
            return Err(format!(
                "It is reached through {}, which is a link or is managed by a cloud service.",
                link.display()
            ));
        }
        let named = Named {
            spellings: ProtectedPaths::new(vec![path.to_path_buf(), real.clone()]),
            real,
        };
        match self.quick_reason(&named) {
            Some(reason) => Err(reason),
            None => Ok(named),
        }
    }

    fn quick_reason(&self, named: &Named) -> Option<String> {
        if let Some(reason) = named.refused_by(&self.zones) {
            return Some(reason);
        }
        let is_of_others = self.profiles.as_ref().is_some_and(|all| named.lies_in(all))
            && !named.lies_in(&self.own_folders);
        if is_of_others {
            return Some("It lies in the profile of another user.".to_owned());
        }
        let is_of_windows = |part: Component<'_>| {
            OF_WINDOWS
                .iter()
                .any(|name| part.as_os_str().eq_ignore_ascii_case(name))
        };
        if named.real.components().any(is_of_windows) {
            return Some("It belongs to Windows.".to_owned());
        }
        if named.real.ancestors().any(is_git) {
            return Some("It is a part of a git repository.".to_owned());
        }
        if let Some(reason) = work_tree_reason(&named.real) {
            return Some(reason);
        }
        self.is_ai_program(&named.real)
            .then(|| "It is a program of your AI folder.".to_owned())
    }

    fn is_ai_program(&self, path: &Path) -> bool {
        path.extension().is_some_and(|extension| {
            extension.eq_ignore_ascii_case("exe") || extension.eq_ignore_ascii_case("dll")
        }) && self.ai.protects(path)
    }
}

fn zones(roots: &Roots, protected: &ProtectedPaths, program: &Path) -> Vec<Zone> {
    use Reach::{Itself, Within};

    let profile = &roots.user_profile;
    let own = |path: &Path| format!("{}, which cclean never touches", path.display());
    let mut zones: Vec<Zone> = protected
        .iter()
        .chain(roots.windows.as_deref())
        .map(|path| Zone::new(path, Within, own(path), ""))
        .collect();
    zones.push(Zone::new(program, Within, "cclean itself", ""));
    if let Some(state) = &roots.state {
        let what = "the plans and runs of cclean";
        zones.push(Zone::new(state.path(), Within, what, ""));
    }
    if let RecycleBin::Folder(bin) = &roots.recycle_bin {
        zones.push(Zone::new(bin, Within, "the Recycle Bin", ""));
    }
    let packages = roots.local_appdata.join(r"Microsoft\WinGet\Packages");
    let what = "the programs that winget installed";
    zones.push(Zone::new(&packages, Within, what, REMOVES_APPS));
    for folder in [Some(&roots.local_appdata), roots.program_data.as_ref()]
        .into_iter()
        .flatten()
    {
        let what = "the setup files that installed apps need";
        let cache = folder.join("Package Cache");
        zones.push(Zone::new(&cache, Within, what, REMOVES_APPS));
    }
    for name in ["projects", "worktrees"] {
        let folder = profile.join(name);
        let what = format!("{}, where your code is", folder.display());
        zones.push(Zone::new(&folder, Within, what, TAKES_BUILD_FOLDERS));
    }

    zones.push(Zone::new(profile, Itself, "your user profile", ""));
    let appdata = profile.join("AppData");
    let mut whole = vec![
        roots.local_appdata.clone(),
        roots.roaming_appdata.clone(),
        roots.downloads.clone(),
    ];
    whole.extend(roots.program_data.clone());
    whole.extend(["Local", "LocalLow", "Roaming"].map(|name| appdata.join(name)));
    whole.extend(["Downloads", "Music", "Videos"].map(|name| profile.join(name)));
    whole.push(appdata);
    zones.extend(whole.iter().map(|folder| {
        let what = format!("{}, which has to stay", folder.display());
        Zone::new(folder, Itself, what, "")
    }));
    zones.extend(TOOL_FOLDERS.iter().map(|name| {
        let what = format!("{name}, the folder of a tool");
        Zone::new(&profile.join(name), Itself, what, TAKES_CACHES)
    }));
    zones
}

/// The folders of the installed apps and of their uninstallers. No app is named: it can be one
/// that cclean does not talk about.
fn app_zones(apps: &[AppEntry], roots: &Roots, protected: &ProtectedPaths) -> Vec<Zone> {
    let mut folders: Vec<PathBuf> = apps
        .iter()
        .flat_map(|app| [app.folder.clone(), uninstaller_folder(app, roots)])
        .flatten()
        .filter(|folder| folder.is_absolute() && folder.parent().is_some())
        .collect();
    folders.sort();
    folders.dedup();
    folders
        .iter()
        .map(|folder| {
            // An app that says it lies in the profile does not own all that is there.
            let reach = if holds_shared(folder, roots, protected) {
                Reach::Itself
            } else {
                Reach::Within
            };
            Zone::new(
                folder,
                reach,
                "the folder of an installed app",
                REMOVES_APPS,
            )
        })
        .collect()
}

fn model_zones(roots: &Roots) -> Result<Vec<Zone>, String> {
    let found = list_models(roots, &[]);
    if found.skipped_dirs > 0 {
        return Err(
            "Some folders with AI models could not be read, so it may hold one.".to_owned(),
        );
    }
    Ok(found
        .models
        .iter()
        .map(|model| Zone::new(&model.path, Reach::Within, "an AI model", DELETES_MODELS))
        .collect())
}

fn spellings(path: &Path) -> ProtectedPaths {
    ProtectedPaths::new(both_spellings(path))
}

/// As it is written, and the real path when there is something.
fn both_spellings(path: &Path) -> Vec<PathBuf> {
    let mut spellings = vec![path.to_path_buf()];
    spellings.extend(fs::canonicalize(path).map(without_verbatim));
    spellings
}

fn is_git(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(".git"))
}

/// Why `path` stays for being in a git work tree: it or a folder above it has an entry `.git`, which
/// is a file in a worktree and in a submodule. What cannot be looked at refuses too.
fn work_tree_reason(path: &Path) -> Option<String> {
    for folder in path.ancestors() {
        match fs::symlink_metadata(folder.join(".git")) {
            Ok(_) if folder == path => return Some("It is a git repository.".to_owned()),
            Ok(_) => {
                return Some(format!(
                    "It lies in a git repository: {}.",
                    folder.display()
                ));
            }
            Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
            Err(err) => {
                return Some(format!(
                    "It could not be seen whether {} is a git repository: {err}.",
                    folder.display()
                ));
            }
        }
    }
    None
}

const OTHER_NAME: &str = "A name in it has a colon, or ends with a dot or a space. Windows could \
                          take another file or folder for it.";

/// Whether Windows could look for another name than the one that is written.
fn has_other_name(path: &Path) -> bool {
    path.components().any(|part| {
        let Component::Normal(name) = part else {
            return false;
        };
        let name = name.to_string_lossy();
        name.contains(':') || name.ends_with(['.', ' '])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_cannot_be_looked_at_is_refused() {
        // Windows takes no name with a NUL, so the look fails with another error than "not found".
        let reason = work_tree_reason(Path::new("C:\\no\0name")).unwrap();

        assert!(reason.starts_with("It could not be seen"), "{reason}");
    }
}
