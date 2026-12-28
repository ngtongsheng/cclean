use std::env;
use std::path::{Component, Path, PathBuf};

use crate::roots::Roots;

const PROTECTED_PROFILE_DIRS: [&str; 5] = ["vault", ".ssh", "Pictures", "Documents", "Desktop"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedPaths {
    paths: Vec<PathBuf>,
}

impl ProtectedPaths {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let paths = paths
            .into_iter()
            .filter(|path| !path.as_os_str().is_empty())
            .map(|path| normalize_path(&path))
            .collect();
        Self { paths }
    }

    pub fn from_roots(roots: &Roots, system_paths: &[PathBuf]) -> Self {
        let mut paths: Vec<PathBuf> = PROTECTED_PROFILE_DIRS
            .iter()
            .map(|name| roots.user_profile.join(name))
            .collect();
        paths.extend(system_paths.iter().cloned());
        Self::new(paths)
    }

    pub fn from_env(roots: &Roots) -> Self {
        let mut system_paths = Vec::new();
        if let Some(system_root) = env::var_os("SystemRoot") {
            system_paths.push(PathBuf::from(system_root));
        }
        if let Some(system_drive) = env::var_os("SystemDrive") {
            let mut windows_old = PathBuf::from(system_drive);
            windows_old.push("\\");
            windows_old.push("Windows.old");
            system_paths.push(windows_old);
        }
        if let Some(program_files) = env::var_os("ProgramFiles") {
            system_paths.push(PathBuf::from(program_files));
        }
        if let Some(program_files_x86) = env::var_os("ProgramFiles(x86)") {
            system_paths.push(PathBuf::from(program_files_x86));
        }
        Self::from_roots(roots, &system_paths)
    }

    /// These paths and `more`.
    pub(crate) fn with(&self, more: &[PathBuf]) -> Self {
        let mut paths = self.paths.clone();
        paths.extend(Self::new(more.to_vec()).paths);
        Self { paths }
    }

    pub fn protects(&self, path: &Path) -> bool {
        let candidate = normalize_path(path);
        self.paths
            .iter()
            .any(|protected| is_within(&candidate, protected))
    }
}

pub(crate) fn normalize_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        env::current_dir().map_or_else(|_| path.to_path_buf(), |cwd| cwd.join(path))
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::Prefix(prefix) => normalized.push(prefix.as_os_str()),
            Component::RootDir => normalized.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(part) => normalized.push(part),
        }
    }
    normalized
}

#[cfg(windows)]
fn is_within(candidate: &Path, base: &Path) -> bool {
    let mut candidate_components = candidate.components();
    base.components().all(|base_component| {
        candidate_components.next().is_some_and(|component| {
            let name = component.as_os_str().to_string_lossy();
            let base_name = base_component.as_os_str().to_string_lossy();
            name.eq_ignore_ascii_case(&base_name)
        })
    })
}

#[cfg(not(windows))]
fn is_within(candidate: &Path, base: &Path) -> bool {
    candidate.starts_with(base)
}
