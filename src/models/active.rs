use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};

use crate::models::list_models;
use crate::roots::Roots;

pub fn running_model_paths() -> Vec<PathBuf> {
    let Ok(system) = System::new_with_specifics(
        RefreshKind::nothing().with_processes(
            ProcessRefreshKind::nothing()
                .with_cmd(UpdateKind::Always)
                .with_cwd(UpdateKind::Always),
        ),
    ) else {
        return Vec::new();
    };

    let mut paths: Vec<PathBuf> = Vec::new();
    for process in system.processes().values() {
        let cwd = process.cwd();
        for path in parse_model_args(process.cmd(), cwd) {
            if !paths.iter().any(|existing| paths_match(existing, &path)) {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths
}

/// Everything that must stay because a process uses it now: the paths as the processes name
/// them, and the model files these lead to, also through a link.
pub(crate) fn active_model_paths(roots: &Roots) -> Vec<PathBuf> {
    let running = running_model_paths();
    if running.is_empty() {
        return running;
    }
    let mut paths: Vec<PathBuf> = list_models(roots, &running)
        .models
        .into_iter()
        .filter(|model| model.active)
        .map(|model| model.path)
        .collect();
    paths.extend(running);
    paths
}

/// The files behind `paths`, for those that exist.
pub(crate) fn real_paths(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter_map(|path| fs::canonicalize(path).ok())
        .collect()
}

pub(crate) fn parse_model_args(args: &[OsString], cwd: Option<&Path>) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].to_string_lossy();
        if arg == "--model" || arg == "-m" {
            if let Some(next) = args.get(index + 1) {
                if !next.is_empty() {
                    paths.push(normalize_path(Path::new(next), cwd));
                }
                index += 2;
                continue;
            }
        } else if let Some(value) = arg
            .strip_prefix("--model=")
            .or_else(|| arg.strip_prefix("-m="))
            && !value.is_empty()
        {
            paths.push(normalize_path(Path::new(value), cwd));
        }
        index += 1;
    }
    paths
}

pub(crate) fn normalize_path(path: &Path, base: Option<&Path>) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else if let Some(base) = base {
        let base = if base.is_absolute() {
            base.to_path_buf()
        } else {
            env::current_dir().map_or_else(|_| base.to_path_buf(), |current| current.join(base))
        };
        base.join(path)
    } else {
        path.to_path_buf()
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
pub(crate) fn paths_match(a: &Path, b: &Path) -> bool {
    let mut a_components = a.components();
    let mut b_components = b.components();
    loop {
        match (a_components.next(), b_components.next()) {
            (None, None) => return true,
            (Some(a_part), Some(b_part)) => {
                let a_name = a_part.as_os_str().to_string_lossy();
                let b_name = b_part.as_os_str().to_string_lossy();
                if !a_name.eq_ignore_ascii_case(&b_name) {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn paths_match(a: &Path, b: &Path) -> bool {
    a == b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    fn test_cwd() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\work")
        } else {
            PathBuf::from("/work")
        }
    }

    #[test]
    fn parses_all_model_flag_forms() {
        let cwd = test_cwd();
        let parsed = parse_model_args(
            &args(&[
                "server.exe",
                "--model",
                "models/a.gguf",
                "--model=models/b.gguf",
                "-m",
                "models/c.gguf",
                "-m=models/d.gguf",
                "--port",
                "8080",
            ]),
            Some(&cwd),
        );

        let expected = vec![
            cwd.join("models").join("a.gguf"),
            cwd.join("models").join("b.gguf"),
            cwd.join("models").join("c.gguf"),
            cwd.join("models").join("d.gguf"),
        ];
        assert_eq!(parsed, expected);
    }

    #[test]
    fn resolves_absolute_paths_without_cwd() {
        let absolute = if cfg!(windows) {
            PathBuf::from(r"D:\ai\models\abs.basalt")
        } else {
            PathBuf::from("/ai/models/abs.basalt")
        };
        let parsed = parse_model_args(
            &args(&[
                "server",
                "--model",
                absolute.to_string_lossy().as_ref(),
                "-m=/opt/other.gguf",
            ]),
            None,
        );
        assert_eq!(parsed, vec![absolute, PathBuf::from("/opt/other.gguf")]);
    }

    #[test]
    fn keeps_relative_path_when_cwd_is_missing() {
        let parsed = parse_model_args(&args(&["server", "-m", "relative/model.gguf"]), None);
        assert_eq!(parsed, vec![PathBuf::from("relative").join("model.gguf")]);
    }

    #[test]
    fn ignores_processes_without_a_model_value() {
        assert!(parse_model_args(&args(&["cclean.exe"]), None).is_empty());
        assert!(parse_model_args(&args(&["server", "--port", "8080"]), None).is_empty());
        assert!(parse_model_args(&args(&["server", "--model"]), None).is_empty());
        assert!(parse_model_args(&args(&["server", "--model="]), None).is_empty());
    }

    #[test]
    fn path_match_is_case_insensitive_only_on_windows() {
        let a = if cfg!(windows) {
            Path::new(r"C:\AI\Models\One.basalt")
        } else {
            Path::new("/AI/Models/One.basalt")
        };
        let b = if cfg!(windows) {
            Path::new(r"c:\ai\models\one.BASALT")
        } else {
            Path::new("/ai/models/one.basalt")
        };
        assert_eq!(paths_match(a, b), cfg!(windows));
        assert!(paths_match(a, a));
    }
}
