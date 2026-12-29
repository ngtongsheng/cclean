//! Which folders belong to one app alone.

use std::fs;
use std::path::{Path, PathBuf};

use super::command::uninstall_command;
use super::registry::AppEntry;
use crate::clean::{ProtectedPaths, lies_in};
use crate::roots::Roots;
use crate::scan::is_link;

/// The install folder of `app`, when what goes missing in it was only of this app: a real folder
/// that is no part of Windows and holds no shared folder and no other app of `entries`.
pub(crate) fn own_folder<'a>(
    app: &'a AppEntry,
    entries: &[AppEntry],
    roots: &Roots,
    protected: &ProtectedPaths,
) -> Option<&'a Path> {
    let folder = app.folder.as_deref()?;
    let is_real =
        fs::symlink_metadata(folder).is_ok_and(|found| found.is_dir() && !is_link(&found));
    if !folder.is_absolute() || folder.parent().is_none() || !is_real {
        return None;
    }
    let windows = roots.windows.as_deref();
    if windows.is_some_and(|windows| lies_in(windows)(folder)) {
        return None;
    }

    let is_inside = lies_in(folder);
    let holds_other = entries
        .iter()
        .filter(|other| other.id != app.id)
        .any(|other| {
            other.folder.as_deref().is_some_and(&is_inside)
                || uninstall_command(other, roots).is_ok_and(|command| is_inside(&command.program))
        });
    (!holds_shared(folder, roots, protected) && !holds_other).then_some(folder)
}

/// Whether a folder that is not of one app is `folder` or lies in it.
pub(crate) fn holds_shared(folder: &Path, roots: &Roots, protected: &ProtectedPaths) -> bool {
    let is_inside = lies_in(folder);
    let programs = roots.local_appdata.join("Programs");
    [
        &roots.user_profile,
        &roots.local_appdata,
        &roots.roaming_appdata,
        &roots.downloads,
        &programs,
    ]
    .into_iter()
    .any(|shared| is_inside(shared))
        || roots.windows.as_deref().is_some_and(&is_inside)
        || protected.any(&is_inside)
}

/// Where the uninstaller of `app` lies, or `None` when a program of Windows removes it.
pub(crate) fn uninstaller_folder(app: &AppEntry, roots: &Roots) -> Option<PathBuf> {
    let program = uninstall_command(app, roots).ok()?.program;
    let of_windows = [
        roots.windows.clone(),
        Some(roots.local_appdata.join(r"Microsoft\WindowsApps")),
    ];
    let is_of_windows = of_windows
        .iter()
        .flatten()
        .any(|folder| lies_in(folder)(&program));
    let folder = program.parent()?;
    (!is_of_windows).then(|| folder.to_path_buf())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::apps::AppRegistry;
    use crate::recycle_bin::RecycleBin;

    fn roots(home: &Path) -> Roots {
        Roots {
            local_appdata: home.join("Local"),
            roaming_appdata: home.join("Roaming"),
            user_profile: home.join("Profile"),
            downloads: home.join("Downloads"),
            recycle_bin: RecycleBin::None,
            windows: Some(home.join("Windows")),
            program_data: None,
            state: None,
            processes: crate::models::running_model_paths,
            apps: AppRegistry::None,
        }
    }

    fn app(id: &str, folder: &Path) -> AppEntry {
        AppEntry {
            id: id.to_owned(),
            folder: Some(folder.to_path_buf()),
            uninstall: Some(format!("\"{}\"", folder.join("un.exe").display())),
            ..AppEntry::default()
        }
    }

    #[test]
    fn a_folder_belongs_to_one_app_alone_or_does_not_count() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let roots = roots(home);
        let protected = ProtectedPaths::from_roots(&roots, &[]);
        for folder in [
            "Local/Programs/Tool",
            "Local/Programs/Suite/Part",
            "Windows/Tool",
        ] {
            let folder = home.join(folder);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("un.exe"), "").unwrap();
        }
        let tool = app("user/Tool", &home.join("Local/Programs/Tool"));
        let part = app("user/Part", &home.join("Local/Programs/Suite/Part"));
        let entries = [tool.clone(), part];
        let is_own = |app: &AppEntry| own_folder(app, &entries, &roots, &protected).is_some();

        assert!(is_own(&tool));
        for shared in [
            "Local/Programs/Suite",
            "Local/Programs",
            "Local",
            "Windows",
            "Windows/Tool",
            "Not there",
        ] {
            assert!(!is_own(&app("user/Other", &home.join(shared))), "{shared}");
        }
        // Another app that says it lies in the same folder.
        let twin = app("pc/Tool", &home.join("Local/Programs/Tool"));
        assert!(!is_own(&twin));

        let uninstaller = uninstaller_folder(&tool, &roots);
        assert_eq!(uninstaller, tool.folder);
        let of_windows = app("pc/Tool", &home.join("Windows/Tool"));
        assert_eq!(uninstaller_folder(&of_windows, &roots), None);
    }
}
