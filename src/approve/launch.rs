//! Starts a program on its own through Windows PowerShell. A program that Rust starts gets the
//! output pipe of our caller too, and an agent that reads that pipe would wait for its end.

use std::ffi::OsStr;
use std::path::Path;

const PROGRAM: &str = "CCLEAN_START_PROGRAM";
const ARGUMENTS: &str = "CCLEAN_START_ARGUMENTS";

/// Every value comes from the environment, so nothing is ever read as script text. The module is
/// named because PowerShell else looks through all of them first, which can take seconds.
const NEW_CONSOLE: &str = "$ErrorActionPreference = 'Stop'
try {
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    Microsoft.PowerShell.Management\\Start-Process -FilePath $env:CCLEAN_START_PROGRAM `
        -ArgumentList $env:CCLEAN_START_ARGUMENTS
} catch {
    [Console]::Error.Write($_.Exception.Message)
    exit 1
}";

/// As above, with the admin prompt of Windows, no window, and the end of the program waited for.
const WITH_ADMIN_RIGHTS: &str = "$ErrorActionPreference = 'Stop'
try {
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    Microsoft.PowerShell.Management\\Start-Process -FilePath $env:CCLEAN_START_PROGRAM `
        -ArgumentList $env:CCLEAN_START_ARGUMENTS -Verb RunAs -WindowStyle Hidden -Wait
} catch {
    [Console]::Error.Write($_.Exception.Message)
    exit 1
}";

/// Starts `program` in a console window of its own and returns while it runs. `secret` is a
/// variable for its environment. An error is a sentence for a person.
pub(super) fn start_in_new_console(
    program: &Path,
    arguments: &[&str],
    secret: (&str, &str),
) -> Result<(), String> {
    start(NEW_CONSOLE, program, arguments, Some(secret))
}

/// Shows the admin prompt of Windows, starts `program` after a yes there and returns when it has
/// ended. The program gets nothing of our environment. An error is a sentence for a person.
pub(crate) fn run_with_admin_rights(program: &Path, arguments: &[&str]) -> Result<(), String> {
    start(WITH_ADMIN_RIGHTS, program, arguments, None)
}

fn start(
    script: &str,
    program: &Path,
    arguments: &[&str],
    secret: Option<(&str, &str)>,
) -> Result<(), String> {
    let cannot = |why: &str| format!("could not start {}: {why}", program.display());
    // `Start-Process` puts quotes around nothing.
    if let Some(argument) = arguments.iter().find(|argument| !is_plain(argument)) {
        return Err(cannot(&format!("\"{argument}\" is not a plain word")));
    }
    let folder = program
        .parent()
        .filter(|_| program.is_absolute())
        .ok_or_else(|| cannot("its path is not a full one"))?;
    let arguments = arguments.join(" ");
    let mut values = vec![
        (PROGRAM, program.as_os_str()),
        (ARGUMENTS, OsStr::new(&arguments)),
    ];
    values.extend(secret.map(|(name, value)| (name, OsStr::new(value))));
    powershell(script, folder, &values).map_err(|why| cannot(&why))
}

fn is_plain(argument: &str) -> bool {
    !argument.is_empty()
        && argument
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_' | '.'))
}

#[cfg(windows)]
fn powershell(script: &str, folder: &Path, values: &[(&str, &OsStr)]) -> Result<(), String> {
    use std::process::{Command, Stdio};

    let program = system_root()
        .map_err(|err| format!("the Windows folder is unknown: {err}"))?
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut command = Command::new(&program);
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .envs(values.iter().copied())
        // The one of PowerShell 7 hides the modules of this one.
        .env_remove("PSModulePath")
        // The new program starts here too, so it does not hold the folder of our caller.
        .current_dir(folder)
        .stdin(Stdio::null());
    hide_console(&mut command);
    let output = command
        .output()
        .map_err(|err| format!("{}: {err}", program.display()))?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(match said.trim() {
        "" => format!("PowerShell ended with {}", output.status),
        said => said.to_owned(),
    })
}

#[cfg(not(windows))]
fn powershell(_: &str, _: &Path, _: &[(&str, &OsStr)]) -> Result<(), String> {
    Err("this works only on Windows".to_owned())
}

/// The environment is no source for it: a caller can set it.
#[cfg(windows)]
pub(crate) fn system_root() -> std::io::Result<std::path::PathBuf> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")?
        .get_value::<String, _>("SystemRoot")
        .map(Into::into)
}

#[cfg(not(windows))]
pub(crate) fn system_root() -> std::io::Result<std::path::PathBuf> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// The program runs without any window.
#[cfg(windows)]
pub(crate) fn hide_console(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub(crate) fn hide_console(_: &mut std::process::Command) {}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::start_in_new_console;

    #[test]
    fn an_argument_that_needs_quotes_starts_nothing() {
        for argument in ["", "p 1", "p1\"", "p1;x", "$x"] {
            let started = start_in_new_console(Path::new(r"C:\x.exe"), &[argument], ("A", "b"));
            assert!(started.unwrap_err().contains("plain word"), "{argument:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_is_not_there_is_a_sentence_without_the_secret() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("it's gone.exe");
        let error = start_in_new_console(&program, &["ask"], ("A", "secret")).unwrap_err();
        assert!(error.contains("it's gone.exe: "), "{error}");
        assert!(!error.contains("secret"), "{error}");
        assert!(!error.contains("PowerShell ended"), "{error}");
    }
}
