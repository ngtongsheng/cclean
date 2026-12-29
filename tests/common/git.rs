//! Real git repositories for tests.

use std::path::Path;
use std::process::Command;

/// Runs git in `dir`. A commit hook sets variables that point to the repository of cclean.
pub fn git(dir: &Path, arguments: &[&str]) {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    let output = command.arg("-C").arg(dir).args(arguments).output().unwrap();
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
}
