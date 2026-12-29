//! The jobs of `trim`, `component-cleanup` and `system-files`: each runs one tool of Windows with
//! compiled arguments. A tool is waited for, and never ended.

use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::jobs::Cleared;
use crate::approve::launch::{hide_console, system_root};
use crate::disk::disk_of;

const LIMIT: Duration = Duration::from_secs(60 * 60);
const LOOK_AGAIN: Duration = Duration::from_millis(50);
/// For what is still in a pipe when the tool has ended.
const LAST_WORDS: Duration = Duration::from_secs(2);
/// How much of the end of an output is kept, in bytes.
const KEPT: usize = 64 * 1024;
const LINE_LENGTH: usize = 200;
/// DISM is done, and Windows wants a restart.
const RESTART_WANTED: i32 = 3010;

pub(super) fn trim(_made: Option<SystemTime>) -> Result<Cleared, String> {
    let windows = windows_folder()?;
    let Some(Component::Prefix(drive)) = windows.components().next() else {
        return Err("The Windows folder is on no drive.".to_owned());
    };
    let drive = drive.as_os_str().to_string_lossy();
    run(&windows, "defrag.exe", &[&drive, "/L"], None)
}

pub(super) fn component_cleanup(_made: Option<SystemTime>) -> Result<Cleared, String> {
    refuse_before_restart()?;
    let windows = windows_folder()?;
    let free = || disk_of(&windows).map(|disk| disk.available);
    let before = free();
    let arguments = [
        "/Online",
        "/Cleanup-Image",
        "/StartComponentCleanup",
        "/NoRestart",
    ];
    let mut cleared = run(&windows, "Dism.exe", &arguments, Some(RESTART_WANTED))?;
    // Other programs write too, so this is only about what the tool freed.
    cleared.freed_bytes = gained(before, free());
    Ok(cleared)
}

pub(super) fn system_files(_made: Option<SystemTime>) -> Result<Cleared, String> {
    refuse_before_restart()?;
    run(&windows_folder()?, "sfc.exe", &["/scannow"], None)
}

/// Whether Windows waits for a restart: to finish an update, or a change of its own parts.
#[cfg(windows)]
pub(crate) fn waits_for_restart() -> io::Result<bool> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    const KEYS: [&str; 2] = [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending",
    ];
    for key in KEYS {
        match RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(key) {
            Ok(_) => return Ok(true),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }
    Ok(false)
}

#[cfg(not(windows))]
pub(crate) fn waits_for_restart() -> io::Result<bool> {
    Err(io::ErrorKind::Unsupported.into())
}

fn refuse_before_restart() -> Result<(), String> {
    let waits = waits_for_restart()
        .map_err(|err| format!("Windows did not say whether it waits for a restart: {err}"))?;
    if waits {
        return Err("Windows waits for a restart. Restart the PC and try again.".to_owned());
    }
    Ok(())
}

fn windows_folder() -> Result<PathBuf, String> {
    system_root().map_err(|err| format!("Windows did not say where its folder is: {err}"))
}

fn gained(before: Option<u64>, after: Option<u64>) -> u64 {
    match (before, after) {
        (Some(before), Some(after)) => after.saturating_sub(before),
        _ => 0,
    }
}

fn run(
    windows: &Path,
    name: &str,
    arguments: &[&str],
    restart_code: Option<i32>,
) -> Result<Cleared, String> {
    let mut command = Command::new(windows.join("System32").join(name));
    command.args(arguments);
    let ran = run_for(command, LIMIT).map_err(|err| format!("{name} could not be run: {err}"))?;
    judge(name, &ran, restart_code)
}

enum Ran {
    Ended {
        code: Option<i32>,
        said: Vec<u8>,
        complained: Vec<u8>,
    },
    /// The time was over first. The program goes on.
    StillRuns(Child),
}

/// Starts `command` without a window and reads what it writes while it runs, so that a full pipe
/// never blocks it.
fn run_for(mut command: Command, limit: Duration) -> io::Result<Ran> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_console(&mut command);
    let mut child = command.spawn()?;
    let said = child.stdout.take().map(Output::of);
    let complained = child.stderr.take().map(Output::of);
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= limit {
            return Ok(Ran::StillRuns(child));
        }
        thread::sleep(LOOK_AGAIN);
    };
    let end = |output: Option<Output>| output.map(Output::end).unwrap_or_default();
    Ok(Ran::Ended {
        code: status.code(),
        said: end(said),
        complained: end(complained),
    })
}

/// The end of what comes out of one pipe, read on a thread of its own.
struct Output {
    kept: Arc<Mutex<Vec<u8>>>,
    closed: Receiver<()>,
}

impl Output {
    fn of(mut pipe: impl Read + Send + 'static) -> Self {
        let kept = Arc::new(Mutex::new(Vec::new()));
        let (close, closed) = mpsc::channel();
        let shared = Arc::clone(&kept);
        thread::spawn(move || {
            let mut next = [0; 4096];
            loop {
                match pipe.read(&mut next) {
                    Ok(0) => break,
                    Ok(count) => {
                        let mut kept = shared.lock().unwrap_or_else(PoisonError::into_inner);
                        kept.extend_from_slice(&next[..count]);
                        if kept.len() > 2 * KEPT {
                            // An even number, so that UTF-16 stays in step.
                            let cut = (kept.len() - KEPT) & !1;
                            kept.drain(..cut);
                        }
                    }
                    Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
            drop(close);
        });
        Self { kept, closed }
    }

    /// What came until the pipe closed. A program that the tool left behind can hold it open, so
    /// this does not wait long.
    fn end(self) -> Vec<u8> {
        // Nothing is ever sent: the end of the thread ends the wait.
        let _ = self.closed.recv_timeout(LAST_WORDS);
        std::mem::take(&mut *self.kept.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// What the run of `name` means. `restart_code` is a second code of success.
fn judge(name: &str, ran: &Ran, restart_code: Option<i32>) -> Result<Cleared, String> {
    let (code, said, complained) = match ran {
        Ran::Ended {
            code,
            said,
            complained,
        } => (code, said, complained),
        Ran::StillRuns(child) => {
            return Err(format!(
                "{name} did not end within {} minutes. Windows still works on it, as process {}, \
                 and cclean did not end it.",
                LIMIT.as_secs() / 60,
                child.id()
            ));
        }
    };
    match *code {
        Some(0) => Ok(Cleared::default()),
        Some(code) if Some(code) == restart_code => Ok(Cleared {
            note: Some("Windows wants a restart to finish it.".to_owned()),
            ..Cleared::default()
        }),
        code => {
            let code =
                code.map_or_else(|| "no exit code".to_owned(), |code| format!("code {code}"));
            let line = last_line(said).or_else(|| last_line(complained));
            Err(match line {
                Some(line) => format!("{name} ended with {code}. It says: {line}"),
                None => format!("{name} ended with {code}."),
            })
        }
    }
}

/// The last line with letters in it. `sfc` writes UTF-16; no text of one byte a letter has a zero.
fn last_line(output: &[u8]) -> Option<String> {
    let text = if output.contains(&0) {
        let units: Vec<u16> = output
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(output).into_owned()
    };
    text.split(['\r', '\n'])
        .map(str::trim)
        .rfind(|line| line.chars().any(char::is_alphabetic))
        .map(|line| line.chars().take(LINE_LENGTH).collect())
}

#[cfg(test)]
mod tests {
    use super::{LINE_LENGTH, Ran, gained, judge, last_line};

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn ended(code: i32, said: &[u8]) -> Ran {
        Ran::Ended {
            code: Some(code),
            said: said.to_vec(),
            complained: Vec::new(),
        }
    }

    #[test]
    fn utf16_and_plain_output_give_the_last_line_with_letters() {
        let text = "\r\nBeginning.\r\n\rVerification 9%\rIt could not do it.\r\n 100 % \r\n\r\n";
        for output in [utf16(text), text.as_bytes().to_vec()] {
            assert_eq!(last_line(&output).as_deref(), Some("It could not do it."));
        }
        assert_eq!(last_line(b"12 %\r\n"), None);
        let long = "x".repeat(LINE_LENGTH + 5);
        assert_eq!(last_line(long.as_bytes()).unwrap().len(), LINE_LENGTH);
    }

    #[test]
    fn a_code_says_whether_it_is_done() {
        let done = judge("Dism.exe", &ended(0, b""), Some(3010)).unwrap();
        assert_eq!(done.note, None);

        let restart = judge("Dism.exe", &ended(3010, b""), Some(3010)).unwrap();
        assert!(restart.note.unwrap().contains("restart"));
        assert!(judge("sfc.exe", &ended(3010, b""), None).is_err());

        let failed = judge("sfc.exe", &ended(2, &utf16("No luck.\r\n")), None).unwrap_err();
        assert_eq!(failed, "sfc.exe ended with code 2. It says: No luck.");
    }

    #[test]
    fn free_space_that_shrank_is_nothing_gained() {
        assert_eq!(gained(Some(10), Some(25)), 15);
        assert_eq!(gained(Some(25), Some(10)), 0);
        assert_eq!(gained(None, Some(10)), 0);
    }

    #[cfg(windows)]
    mod programs {
        use std::process::Command;
        use std::time::Duration;

        use super::super::{Ran, judge, last_line, run_for};
        use crate::approve::launch::system_root;

        fn program(name: &str) -> Command {
            Command::new(system_root().unwrap().join("System32").join(name))
        }

        #[test]
        fn a_program_that_writes_more_than_a_pipe_holds_ends() {
            let mut command = program("cmd.exe");
            command.args(["/d", "/c", "for /L %i in (1,1,30000) do @echo line %i"]);

            let ran = run_for(command, Duration::from_secs(120)).unwrap();

            let Ran::Ended { code, said, .. } = ran else {
                panic!("it was not waited for");
            };
            assert_eq!(code, Some(0));
            assert_eq!(last_line(&said).as_deref(), Some("line 30000"));
        }

        #[test]
        fn a_program_that_outlasts_the_limit_goes_on() {
            let mut command = program("ping.exe");
            command.args(["-n", "30", "127.0.0.1"]);

            let mut ran = run_for(command, Duration::from_millis(100)).unwrap();

            let error = judge("ping.exe", &ran, None).unwrap_err();
            assert!(error.contains("still works on it"), "{error}");
            let Ran::StillRuns(child) = &mut ran else {
                panic!("it ended");
            };
            assert!(child.try_wait().unwrap().is_none());
            child.kill().unwrap();
            child.wait().unwrap();
        }
    }
}
