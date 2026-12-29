//! Runs the uninstaller of one app and tells what became of the app. The registry entry decides:
//! exit codes only explain, because many uninstallers go on in a copy of themselves.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use super::command::UninstallCommand;
use super::registry::AppRegistry;
use crate::approve::Place;
use crate::approve::launch::{Ended, run_and_wait};

const STAND_IN: &str = "stand-ins/uninstall.txt";
const STARTED: &str = "stand-ins/started.txt";

const CANCELLED: i32 = 1602;
const RESTART_STARTED: i32 = 1641;
const RESTART_NEEDED: i32 = 3010;

/// How long to wait for an uninstaller.
#[derive(Debug, Clone, Copy)]
pub struct Patience {
    /// From the start, everything together.
    pub total: Duration,
    /// For the entry to go away after the program has ended.
    pub after_end: Duration,
    pub between_looks: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            total: Duration::from_secs(30 * 60),
            after_end: Duration::from_secs(2 * 60),
            between_looks: Duration::from_secs(1),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    Gone,
    /// Gone, and Windows wants a restart to finish.
    GoneAfterRestart,
    StillInstalled(StillInstalled),
}

/// Why an app is still there. Its text is a sentence for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StillInstalled {
    NotStarted(String),
    AdminDeclined,
    Cancelled,
    /// The uninstaller ended with this code, or with one that cannot be read.
    Ended(Option<i32>),
    /// It still runs; nothing ends it.
    TimeOver,
    /// The registry could not be read, so nobody knows.
    Unclear(String),
}

impl fmt::Display for StillInstalled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotStarted(why) => write!(f, "The uninstaller did not start: {why}"),
            Self::AdminDeclined => f.write_str("The admin prompt of Windows was declined."),
            Self::Cancelled => f.write_str("The uninstaller was cancelled."),
            Self::Ended(Some(0)) => {
                f.write_str("The uninstaller ended without an error, but the app is still there.")
            }
            Self::Ended(Some(code)) => write!(
                f,
                "The uninstaller ended with code {code}, and the app is still there."
            ),
            Self::Ended(None) => f.write_str("The uninstaller ended, but the app is still there."),
            Self::TimeOver => {
                f.write_str("The uninstaller still runs, and cclean stopped waiting for it.")
            }
            Self::Unclear(why) => write!(f, "It is unclear whether the app is gone: {why}"),
        }
    }
}

/// Runs `command`, which was made for the entry `id` of `registry`, and waits. In a test home
/// nothing is started.
pub fn uninstall(
    command: &UninstallCommand,
    id: &str,
    registry: &AppRegistry,
    place: &Place,
    patience: Patience,
) -> Removal {
    match place {
        Place::Pc => start_and_look(command, id, registry, patience),
        Place::TestHome(home) => stand_in(command, id, registry, home)
            .unwrap_or_else(|why| Removal::StillInstalled(StillInstalled::NotStarted(why))),
        Place::MovedState => Removal::StillInstalled(StillInstalled::NotStarted(
            "CCLEAN_HOME is set, so nothing runs here.".to_owned(),
        )),
    }
}

fn start_and_look(
    command: &UninstallCommand,
    id: &str,
    registry: &AppRegistry,
    patience: Patience,
) -> Removal {
    let started = Instant::now();
    let ended = match run_and_wait(&command.program, &command.arguments, patience.total) {
        Ok(ended) => ended,
        Err(why) => return Removal::StillInstalled(StillInstalled::NotStarted(why)),
    };
    let (code, look_for) = match ended {
        Ended::Declined => return Removal::StillInstalled(StillInstalled::AdminDeclined),
        // One look: the entry can be gone while a last window is open.
        Ended::StillRunning => (None, Duration::ZERO),
        Ended::Code(code) => (Some(code), patience.after_end),
        Ended::UnknownCode => (None, patience.after_end),
    };
    let look_for = look_for.min(patience.total.saturating_sub(started.elapsed()));
    match wait_until_gone(id, registry, look_for, patience.between_looks) {
        Ok(true) if matches!(code, Some(RESTART_NEEDED | RESTART_STARTED)) => {
            Removal::GoneAfterRestart
        }
        Ok(true) => Removal::Gone,
        Ok(false) => Removal::StillInstalled(match code {
            _ if ended == Ended::StillRunning => StillInstalled::TimeOver,
            Some(CANCELLED) => StillInstalled::Cancelled,
            code => StillInstalled::Ended(code),
        }),
        Err(why) => Removal::StillInstalled(StillInstalled::Unclear(why)),
    }
}

/// Looks at least once. An error counts only when it is what the last look gave.
fn wait_until_gone(
    id: &str,
    registry: &AppRegistry,
    look_for: Duration,
    between_looks: Duration,
) -> Result<bool, String> {
    let started = Instant::now();
    loop {
        let installed = registry.has(id);
        if matches!(installed, Ok(false)) {
            return Ok(true);
        }
        if started.elapsed() >= look_for {
            return installed.map(|_| false).map_err(|err| err.to_string());
        }
        thread::sleep(between_looks);
    }
}

/// What `stand-ins/uninstall.txt` says about `id`, after the command is written down.
fn stand_in(
    command: &UninstallCommand,
    id: &str,
    registry: &AppRegistry,
    home: &Path,
) -> Result<Removal, String> {
    let list = home.join(STAND_IN);
    let text = match fs::read_to_string(&list) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => String::new(),
        Err(err) => return Err(format!("{}: {err}", list.display())),
    };
    write_down(command, home).map_err(|err| format!("{STARTED}: {err}"))?;
    let answer = text
        .lines()
        .filter_map(|line| line.trim().rsplit_once('='))
        .find(|(app, _)| *app == id)
        .map_or("stays", |(_, answer)| answer);
    let removal = match answer {
        "done" => Removal::Gone,
        "restart" => Removal::GoneAfterRestart,
        "cancelled" => return Ok(Removal::StillInstalled(StillInstalled::Cancelled)),
        "stays" => return Ok(Removal::StillInstalled(StillInstalled::Ended(Some(0)))),
        other => return Err(format!("{STAND_IN} says \"{other}\" for {id}")),
    };
    registry
        .remove_stand_in(id)
        .map_err(|err| err.to_string())?;
    Ok(removal)
}

/// In a test home a command is written down instead of started.
pub(crate) fn write_down(command: &impl fmt::Display, home: &Path) -> std::io::Result<()> {
    let path = home.join(STARTED);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut started = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(started, "{command}")
}

#[cfg(all(test, windows))]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::Duration;

    use tempfile::TempDir;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    use super::{Patience, Removal, StillInstalled, UninstallCommand, start_and_look, uninstall};
    use crate::approve::Place;
    use crate::approve::launch::system_root;
    use crate::apps::{AppRegistry, test_key};

    const ID: &str = "user/tool";
    const SHORT: Patience = Patience {
        total: Duration::from_secs(60),
        after_end: Duration::from_millis(50),
        between_looks: Duration::from_millis(10),
    };

    /// A test home with the app `user/tool`. Its key goes away with it.
    struct Home {
        dir: TempDir,
        key: String,
    }

    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let key = test_key(dir.path());
            for app in ["tool", "other"] {
                RegKey::predef(HKEY_CURRENT_USER)
                    .create_subkey(format!(r"{key}\user\{app}"))
                    .unwrap();
            }
            Self { dir, key }
        }

        fn registry(&self) -> AppRegistry {
            AppRegistry::TestKey(self.key.clone())
        }

        fn has(&self, id: &str) -> bool {
            self.registry().has(id).unwrap()
        }

        /// The Windows command prompt with `script`, as the harmless program of a test.
        fn script(&self, script: &str) -> UninstallCommand {
            let path = self.dir.path().join("work.cmd");
            fs::write(&path, format!("@echo off\r\n{script}\r\n")).unwrap();
            UninstallCommand {
                program: system_root().unwrap().join(r"System32\cmd.exe"),
                arguments: format!("/d /c {}", path.display()),
            }
        }

        fn delete_entry(&self) -> String {
            format!(r"reg delete HKCU\{}\user\tool /f >nul", self.key)
        }

        fn run(&self, script: &str, patience: Patience) -> Removal {
            start_and_look(&self.script(script), ID, &self.registry(), patience)
        }

        fn stand_in(&self, lines: &str) -> Removal {
            fs::create_dir_all(self.dir.path().join("stand-ins")).unwrap();
            fs::write(self.dir.path().join("stand-ins/uninstall.txt"), lines).unwrap();
            let command = UninstallCommand {
                program: PathBuf::from(r"C:\not there\un.exe"),
                arguments: "/S".to_owned(),
            };
            let place = Place::TestHome(self.dir.path().to_path_buf());
            uninstall(&command, ID, &self.registry(), &place, SHORT)
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.key);
        }
    }

    fn stays(why: StillInstalled) -> Removal {
        Removal::StillInstalled(why)
    }

    #[test]
    fn the_entry_decides_and_the_exit_code_explains() {
        let home = Home::new();
        for (code, why) in [
            (0, StillInstalled::Ended(Some(0))),
            (7, StillInstalled::Ended(Some(7))),
            (1602, StillInstalled::Cancelled),
            (3010, StillInstalled::Ended(Some(3010))),
        ] {
            assert_eq!(home.run(&format!("exit {code}"), SHORT), stays(why));
        }
        let gone = home.run(&format!("{}\r\nexit 7", home.delete_entry()), SHORT);
        assert_eq!(gone, Removal::Gone);
        assert_eq!(home.run("exit 3010", SHORT), Removal::GoneAfterRestart);
        assert_eq!(home.run("exit 1641", SHORT), Removal::GoneAfterRestart);
    }

    #[test]
    fn an_uninstaller_that_goes_on_in_a_copy_is_given_time() {
        let home = Home::new();
        let copy = home.dir.path().join("copy.cmd");
        let work = format!("@ping -n 3 127.0.0.1 >nul\r\n@{}\r\n", home.delete_entry());
        fs::write(&copy, work).unwrap();
        let patience = Patience {
            after_end: Duration::from_secs(30),
            ..SHORT
        };
        let script = format!("start \"\" /b cmd /d /c {}\r\nexit 0", copy.display());

        assert_eq!(home.run(&script, patience), Removal::Gone);
    }

    #[test]
    fn a_program_that_does_not_end_is_left_alone() {
        let home = Home::new();
        let patience = Patience {
            total: Duration::from_millis(300),
            ..SHORT
        };
        let removal = home.run("ping -n 4 127.0.0.1 >nul", patience);
        assert_eq!(removal, stays(StillInstalled::TimeOver));
    }

    #[test]
    fn a_program_that_is_not_there_is_a_reason() {
        let home = Home::new();
        let command = UninstallCommand {
            program: home.dir.path().join("gone.exe"),
            arguments: String::new(),
        };
        let removal = start_and_look(&command, ID, &home.registry(), SHORT);
        let Removal::StillInstalled(StillInstalled::NotStarted(why)) = removal else {
            panic!("{removal:?}");
        };
        assert!(why.contains("gone.exe"), "{why}");
    }

    #[test]
    fn a_test_home_reads_the_result_and_writes_the_command_down() {
        for (lines, wanted, installed) in [
            ("user/tool=done", Removal::Gone, false),
            ("user/tool=restart", Removal::GoneAfterRestart, false),
            (
                "user/tool=cancelled",
                stays(StillInstalled::Cancelled),
                true,
            ),
            (
                "user/tool=stays",
                stays(StillInstalled::Ended(Some(0))),
                true,
            ),
            (
                "user/other=done",
                stays(StillInstalled::Ended(Some(0))),
                true,
            ),
        ] {
            let home = Home::new();
            assert_eq!(home.stand_in(lines), wanted, "{lines}");
            assert_eq!(home.has(ID), installed, "{lines}");
            assert!(home.has("user/other"), "{lines}");
            let started = fs::read_to_string(home.dir.path().join("stand-ins/started.txt"));
            assert_eq!(started.unwrap(), "\"C:\\not there\\un.exe\" /S\n");
        }
    }

    #[test]
    fn a_wrong_stand_in_and_a_moved_state_folder_remove_nothing() {
        let home = Home::new();
        let not_started = |removal| {
            matches!(
                removal,
                Removal::StillInstalled(StillInstalled::NotStarted(_))
            )
        };
        assert!(not_started(home.stand_in("user/tool=dnoe")));

        let marker = home.dir.path().join("ran.txt");
        let command = home.script(&format!("echo x>{}", marker.display()));
        let place = Place::MovedState;
        let removal = uninstall(&command, ID, &home.registry(), &place, SHORT);
        assert!(not_started(removal));
        assert!(!marker.exists());
        assert!(home.has(ID));
    }
}
