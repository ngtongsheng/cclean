use std::ffi::OsStr;
use std::fs;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::approve::launch::hide_console;

/// A kind of folder that a tool makes again. The name alone is never enough where the folder
/// could hold files that a person made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildFolder {
    CargoTarget,
    NodeModules,
    Next,
    PythonVenv,
    /// `dist` and `build`.
    Output,
}

impl BuildFolder {
    /// Whether the folder at `path` has a name of this kind and the proof that a tool made it.
    pub(crate) fn is_proven(self, path: &Path) -> bool {
        let (Some(name), Some(parent)) = (path.file_name().and_then(OsStr::to_str), path.parent())
        else {
            return false;
        };
        match (self, name) {
            (Self::CargoTarget, "target") => is_cargo_output(path, parent),
            (Self::NodeModules, "node_modules") => true,
            (Self::Next, ".next") => parent.join("package.json").is_file(),
            (Self::PythonVenv, ".venv") => {
                path.join("pyvenv.cfg").is_file()
                    && has_file(
                        parent,
                        &["pyproject.toml", "requirements.txt", "setup.py", "Pipfile"],
                    )
            }
            // Git is a program to start, so it is asked last. The search for repositories needs
            // the whole folder and runs only for what git calls build output.
            (Self::Output, "dist" | "build") => {
                has_build_tool(parent)
                    && fs::symlink_metadata(path.join(".git")).is_err()
                    && is_ignored_and_untracked(parent, name)
                    && !holds_repository(path)
            }
            _ => false,
        }
    }
}

fn has_file(dir: &Path, names: &[&str]) -> bool {
    names.iter().any(|name| dir.join(name).is_file())
}

fn is_cargo_output(path: &Path, parent: &Path) -> bool {
    parent.join("Cargo.toml").is_file() || has_file(path, &["CACHEDIR.TAG", ".rustc_info.json"])
}

fn has_build_tool(parent: &Path) -> bool {
    has_file(parent, &["pyproject.toml", "setup.py"]) || has_build_script(parent)
}

fn has_build_script(parent: &Path) -> bool {
    let Ok(text) = fs::read(parent.join("package.json")) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&text).is_ok_and(|package| {
        package["scripts"]["build"]
            .as_str()
            .is_some_and(|script| !script.trim().is_empty())
    })
}

/// Anything but a clear answer from git is a no.
fn is_ignored_and_untracked(parent: &Path, name: &str) -> bool {
    git(parent, &["check-ignore", "-q", "--", name]).is_some_and(|output| output.status.success())
        // On Windows git can know the folder as `Build` while it is `build` on the disk.
        && git(parent, &["--icase-pathspecs", "ls-files", "--", name])
            .is_some_and(|output| output.status.success() && output.stdout.is_empty())
}

fn git(parent: &Path, arguments: &[&str]) -> Option<Output> {
    let mut command = Command::new("git");
    // Such a variable can name another repository or change what a path means.
    for (name, _) in std::env::vars_os() {
        if name
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("GIT_")
        {
            command.env_remove(name);
        }
    }
    command
        .args(["-c", "core.fsmonitor=false", "-C"])
        .arg(parent)
        .args(arguments)
        .stdin(Stdio::null());
    hide_console(&mut command);
    command.output().ok()
}

/// Git does not look into a repository inside an ignored folder, so its files are not known as
/// tracked. A folder that cannot be read may hold one.
fn holds_repository(dir: &Path) -> bool {
    let mut waiting = vec![dir.to_path_buf()];
    while let Some(dir) = waiting.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            return true;
        };
        for entry in entries {
            let Ok(entry) = entry else { return true };
            if entry.file_name() == ".git" {
                return true;
            }
            match entry.file_type() {
                // Links are not followed, and a delete does not follow them either.
                Ok(kind) if kind.is_dir() => waiting.push(entry.path()),
                Ok(_) => {}
                Err(_) => return true,
            }
        }
    }
    false
}
