//! Starts a program on its own through Windows PowerShell. A program that Rust starts gets the
//! output pipe of our caller too, and an agent that reads that pipe would wait for its end.

use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

const PROGRAM: &str = "CCLEAN_START_PROGRAM";
const ARGUMENTS: &str = "CCLEAN_START_ARGUMENTS";
const FOLDER: &str = "CCLEAN_START_FOLDER";
const LIMIT: &str = "CCLEAN_START_LIMIT";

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
/// Not with `-Wait`, which also waits for what the program leaves behind, such as a repair tool that
/// outlasts its time.
const WITH_ADMIN_RIGHTS: &str = "$ErrorActionPreference = 'Stop'
try {
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    $started = Microsoft.PowerShell.Management\\Start-Process -FilePath $env:CCLEAN_START_PROGRAM `
        -ArgumentList $env:CCLEAN_START_ARGUMENTS -Verb RunAs -WindowStyle Hidden -PassThru
    $started.WaitForExit()
} catch {
    [Console]::Error.Write($_.Exception.Message)
    exit 1
}";

/// Starts through the Windows shell, which shows the admin prompt when the program wants one, and
/// waits for the program itself but not for what it leaves behind. This is the .NET call below
/// `Start-Process`: that one refuses empty arguments, and its error has no code that tells a
/// declined prompt (1223) from other errors.
const AND_WAIT: &str = "$ErrorActionPreference = 'Stop'
try {
    [Console]::OutputEncoding = [Text.Encoding]::UTF8
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $env:CCLEAN_START_PROGRAM
    $start.Arguments = $env:CCLEAN_START_ARGUMENTS
    $start.WorkingDirectory = $env:CCLEAN_START_FOLDER
    $start.UseShellExecute = $true
    $limit = [long]$env:CCLEAN_START_LIMIT
    Microsoft.PowerShell.Management\\Remove-Item -Path Env:CCLEAN_*
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $process = [Diagnostics.Process]::Start($start)
} catch {
    $cause = $_.Exception.GetBaseException()
    if ($cause -is [ComponentModel.Win32Exception] -and $cause.NativeErrorCode -eq 1223) {
        [Console]::Out.Write('declined')
        exit 0
    }
    [Console]::Error.Write($cause.Message)
    exit 1
}
try {
    $left = [Math]::Max(0, $limit - $clock.ElapsedMilliseconds)
    if ($process.WaitForExit([int]$left)) {
        [Console]::Out.Write([string]$process.ExitCode)
    } else {
        [Console]::Out.Write('running')
    }
} catch {
    [Console]::Out.Write('unknown')
}";

/// How a program that was waited for came to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ended {
    Code(i32),
    /// Windows may not tell the code of a program with admin rights.
    UnknownCode,
    /// The time was over first.
    StillRunning,
    /// The person said no at the admin prompt, so nothing ran.
    Declined,
}

/// Starts `program` in its own folder and console, with `arguments` passed on as they are, and
/// waits at most `limit` for its end. No `CCLEAN_` variable reaches it. An error is a sentence
/// for a person.
pub(crate) fn run_and_wait(
    program: &Path,
    arguments: &str,
    limit: Duration,
) -> Result<Ended, String> {
    let cannot = |why: &str| format!("could not start {}: {why}", program.display());
    let folder = folder_of(program).map_err(cannot)?;
    // PowerShell itself must not hold the folder that the program may want to delete.
    let windows = system_root().map_err(|err| cannot(&format!("no Windows folder: {err}")))?;
    let limit = limit.as_millis().min(i32::MAX.unsigned_abs().into());
    let limit = limit.to_string();
    let values = [
        (PROGRAM, program.as_os_str()),
        (ARGUMENTS, OsStr::new(arguments)),
        (FOLDER, folder.as_os_str()),
        (LIMIT, OsStr::new(&limit)),
    ];
    let said = powershell(AND_WAIT, &windows, &values).map_err(|why| cannot(&why))?;
    Ok(match said.trim() {
        "declined" => Ended::Declined,
        "running" => Ended::StillRunning,
        code => code.parse().map_or(Ended::UnknownCode, Ended::Code),
    })
}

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
    let folder = folder_of(program).map_err(cannot)?;
    let arguments = arguments.join(" ");
    let mut values = vec![
        (PROGRAM, program.as_os_str()),
        (ARGUMENTS, OsStr::new(&arguments)),
    ];
    values.extend(secret.map(|(name, value)| (name, OsStr::new(value))));
    powershell(script, folder, &values)
        .map(drop)
        .map_err(|why| cannot(&why))
}

fn folder_of(program: &Path) -> Result<&Path, &'static str> {
    program
        .parent()
        .filter(|_| program.is_absolute())
        .ok_or("its path is not a full one")
}

fn is_plain(argument: &str) -> bool {
    !argument.is_empty()
        && argument
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || matches!(letter, '-' | '_' | '.'))
}

/// Runs a script that is compiled in and returns what it wrote. `values` are variables for its
/// environment, so nothing is ever read as script text. An error is what the script says.
pub(crate) fn run_script(script: &str, values: &[(&str, &OsStr)]) -> Result<String, String> {
    let windows = system_root().map_err(|err| format!("the Windows folder is unknown: {err}"))?;
    powershell(script, &windows, values)
}

/// What the script wrote.
#[cfg(windows)]
fn powershell(script: &str, folder: &Path, values: &[(&str, &OsStr)]) -> Result<String, String> {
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
        // What the script starts is here too, unless it says otherwise, so that it does not hold
        // the folder of our caller.
        .current_dir(folder)
        .stdin(Stdio::null());
    hide_console(&mut command);
    let output = command
        .output()
        .map_err(|err| format!("{}: {err}", program.display()))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(match said.trim() {
        "" => format!("PowerShell ended with {}", output.status),
        said => said.to_owned(),
    })
}

#[cfg(not(windows))]
fn powershell(_: &str, _: &Path, _: &[(&str, &OsStr)]) -> Result<String, String> {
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
    #[cfg(windows)]
    use super::{Ended, run_and_wait, system_root};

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

    /// Runs the command prompt of Windows with `arguments`.
    #[cfg(windows)]
    fn prompt(arguments: &str, limit: std::time::Duration) -> Ended {
        let program = system_root().unwrap().join(r"System32\cmd.exe");
        run_and_wait(&program, arguments, limit).unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn a_program_is_waited_for_but_not_what_it_leaves_behind() {
        use std::fs;
        use std::time::Duration;

        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name).display().to_string();
        let child = format!(
            "@ping -n 11 127.0.0.1 >nul\r\n@echo x>{}\r\n",
            at("late.txt")
        );
        fs::write(at("child.cmd"), child).unwrap();
        let script = format!(
            "@set >{}\r\n@cd >{}\r\n@start \"\" /b cmd /d /c {}\r\n@exit 7\r\n",
            at("variables.txt"),
            at("folder.txt"),
            at("child.cmd"),
        );
        fs::write(at("work.cmd"), script).unwrap();

        let ended = prompt(
            &format!("/d /c {}", at("work.cmd")),
            Duration::from_secs(60),
        );

        assert_eq!(ended, Ended::Code(7));
        assert!(!dir.path().join("late.txt").exists());
        let variables = fs::read(at("variables.txt")).unwrap();
        let variables = String::from_utf8_lossy(&variables).to_uppercase();
        assert!(variables.contains("SYSTEMROOT="), "{variables}");
        let ours = |line: &str| line.starts_with("CCLEAN_");
        assert!(!variables.lines().any(ours), "{variables}");
        let folder = fs::read_to_string(at("folder.txt")).unwrap();
        assert!(
            folder.trim().to_lowercase().ends_with("system32"),
            "{folder}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn arguments_arrive_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let said = dir.path().join("said.txt");
        let text = r#"/D="a b" $(calc); 'x' `n $env:TEMP "c""#;

        let ended = prompt(
            &format!("/d /c echo {text}>{}", said.display()),
            std::time::Duration::from_secs(60),
        );

        assert_eq!(ended, Ended::Code(0));
        assert_eq!(std::fs::read_to_string(said).unwrap().trim_end(), text);
    }

    #[cfg(windows)]
    #[test]
    fn waiting_ends_when_the_time_is_over() {
        let ended = prompt("/d /c ping -n 4 127.0.0.1 >nul", std::time::Duration::ZERO);
        assert_eq!(ended, Ended::StillRunning);
    }

    #[cfg(windows)]
    #[test]
    fn a_program_that_cannot_be_waited_for_is_a_sentence() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("it's [gone].exe");
        let error = run_and_wait(&program, "", std::time::Duration::ZERO).unwrap_err();
        assert!(error.contains("it's [gone].exe: "), "{error}");
        assert!(!error.contains("PowerShell ended"), "{error}");
    }
}
