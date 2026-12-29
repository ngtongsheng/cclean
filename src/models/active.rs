use std::env;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};

use crate::models::list_models;
use crate::roots::Roots;

/// Gives the model paths that running processes name, see `running_model_paths`.
pub type ProcessList = fn() -> Result<Vec<PathBuf>, ProcessError>;

/// The running programs could not be read, so no model is known to be free.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessError(pub String);

impl fmt::Display for ProcessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the list of running programs could not be read: {}",
            self.0
        )
    }
}

impl std::error::Error for ProcessError {}

fn read_processes() -> Result<System, ProcessError> {
    let system = System::new_with_specifics(
        RefreshKind::nothing().with_processes(
            ProcessRefreshKind::nothing()
                .with_exe(UpdateKind::Always)
                .with_cmd(UpdateKind::Always)
                .with_cwd(UpdateKind::Always),
        ),
    )
    .map_err(|err| ProcessError(err.to_string()))?;
    // This process runs, so an empty list was not read.
    if system.processes().is_empty() {
        return Err(ProcessError("it is empty".to_owned()));
    }
    Ok(system)
}

/// The programs that run with a model, and these models.
pub(crate) fn model_programs() -> Result<Vec<PathBuf>, ProcessError> {
    let system = read_processes()?;
    let mut paths = Vec::new();
    for process in system.processes().values() {
        let models = parse_model_args(process.cmd(), process.cwd());
        if models.is_empty() {
            continue;
        }
        let program = process
            .exe()
            .filter(|path| !path.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .or_else(|| process.cmd().first().map(PathBuf::from));
        paths.extend(program);
        paths.extend(models);
    }
    Ok(paths)
}

/// A path is relative when the working folder of its process is unknown.
pub fn running_model_paths() -> Result<Vec<PathBuf>, ProcessError> {
    let system = read_processes()?;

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
    Ok(paths)
}

/// Everything that must stay because a process uses it now: the paths as the processes name
/// them, and the model files these lead to, also through a link.
pub(crate) fn active_model_paths(roots: &Roots) -> Result<Vec<PathBuf>, ProcessError> {
    let running = (roots.processes)()?;
    if running.is_empty() {
        return Ok(running);
    }
    let mut paths: Vec<PathBuf> = list_models(roots, &running)
        .models
        .into_iter()
        .filter(|model| model.active == Some(true))
        .map(|model| model.path)
        .collect();
    // A relative path says nothing about a folder; the models it ends are listed above.
    paths.extend(running.into_iter().filter(|path| path.is_absolute()));
    Ok(paths)
}

/// Whether `model` is what a process named with `named`. A relative name stands for every
/// model whose path ends with it.
pub(crate) fn names_model(named: &Path, model: &Path) -> bool {
    if named.is_absolute() {
        return paths_match(&normalize_path(named, None), model);
    }
    let parts = |path: &Path| -> Vec<PathBuf> {
        path.components()
            .filter(|component| matches!(component, Component::Normal(_)))
            .map(|component| PathBuf::from(component.as_os_str()))
            .collect()
    };
    let (named, model) = (parts(named), parts(model));
    !named.is_empty()
        && named.len() <= model.len()
        && named
            .iter()
            .rev()
            .zip(model.iter().rev())
            .all(|(a, b)| paths_match(a, b))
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
