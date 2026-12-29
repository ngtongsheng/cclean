//! What starts by itself for the user: the `Run` values, the files of the Startup folder and
//! the scheduled tasks. Each entry comes with the one program that it starts, or none when that
//! is not clear, and with a copy of all that is needed to put it back.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::ops::Range;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::command::{RUNS_OTHER_THINGS, is_full_path};
use super::registry::AppRegistry;
use crate::approve::launch::system_root;
use crate::roots::Roots;
use crate::scan::is_link;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub(crate) const STARTUP: &str = r"Microsoft\Windows\Start Menu\Programs\Startup";
/// The scheduled tasks of a test home.
pub(super) const TASKS_STAND_IN: &str = "stand-ins/tasks.xml";
/// The names of the tasks of a test home that cannot be deleted or switched, one per line.
pub(super) const DENIED_STAND_IN: &str = "stand-ins/tasks-denied.txt";
/// A shortcut or a script that starts one program is far smaller.
const LARGEST_STARTUP_FILE: u64 = 1024 * 1024;
const PROGRAM_EXTENSIONS: [&str; 10] = [
    "exe", "bat", "cmd", "vbs", "wsf", "ps1", "py", "pyw", "ahk", "jar",
];
const LABELS: [&str; 3] = ["Run: ", "Startup: ", "Task: "];

/// The registry type of a `Run` value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunValueType {
    #[serde(rename = "REG_SZ")]
    Text,
    #[serde(rename = "REG_EXPAND_SZ")]
    ExpandText,
}

/// One autostart entry exactly as it was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AutostartCopy {
    Run {
        name: String,
        value_type: RunValueType,
        data: Vec<u8>,
    },
    Startup {
        name: String,
        bytes: Vec<u8>,
    },
    Task {
        name: String,
        xml: String,
    },
}

impl AutostartCopy {
    /// The name under which the entry is listed and taken.
    pub fn label(&self) -> String {
        let (label, name) = match self {
            Self::Run { name, .. } => (LABELS[0], name),
            Self::Startup { name, .. } => (LABELS[1], name),
            Self::Task { name, .. } => (LABELS[2], name),
        };
        format!("{label}{name}")
    }

    /// Changes when anything of the entry changes.
    pub(crate) fn digest(&self) -> String {
        Sha256::digest(format!("{self:?}").as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// Whether the path of an item names an autostart entry. No full path starts like this.
pub fn is_autostart_entry(path: &Path) -> bool {
    path.to_str()
        .is_some_and(|path| LABELS.iter().any(|label| path.starts_with(label)))
}

pub(crate) struct AutostartEntry {
    pub copy: AutostartCopy,
    pub program: Option<PathBuf>,
}

#[derive(Default)]
pub(crate) struct Autostart {
    pub entries: Vec<AutostartEntry>,
    /// How many of the three sources could not be read.
    pub unreadable: u64,
}

/// Where the three sources of this call are.
pub(crate) enum Sources<'a> {
    Pc { windows: &'a Path },
    TestHome { key: &'a str, home: &'a Path },
}

pub(crate) fn sources(roots: &Roots) -> Option<Sources<'_>> {
    match &roots.apps {
        AppRegistry::None => None,
        AppRegistry::Pc => Some(Sources::Pc {
            windows: roots.windows.as_deref()?,
        }),
        // The state folder of a test home lies directly in it.
        AppRegistry::TestKey(key) => Some(Sources::TestHome {
            key,
            home: roots.state.as_ref()?.path().parent()?,
        }),
    }
}

impl Sources<'_> {
    pub(crate) fn run_key(&self) -> String {
        match self {
            Self::Pc { .. } => RUN_KEY.to_owned(),
            Self::TestHome { key, .. } => format!(r"{key}\Run"),
        }
    }
}

pub(crate) fn read_autostart(roots: &Roots) -> Autostart {
    let mut found = Autostart::default();
    let Some(sources) = sources(roots) else {
        return found;
    };
    let startup = roots.roaming_appdata.join(STARTUP);
    let lists = [
        run_values(&sources.run_key()),
        startup_files(&startup),
        tasks(&sources),
    ];
    for list in lists {
        match list {
            Ok(entries) => found.entries.extend(entries),
            Err(_) => found.unreadable += 1,
        }
    }
    found
}

/// Takes the entry out. An error is a sentence for a person.
pub(crate) fn remove_autostart(roots: &Roots, entry: &AutostartCopy) -> Result<(), String> {
    let sources = sources(roots).ok_or("Autostart entries are not changed here.")?;
    match entry {
        AutostartCopy::Run { name, .. } => delete_run_value(&sources.run_key(), name)
            .map_err(|err| format!("The Run value could not be deleted: {err}")),
        AutostartCopy::Startup { name, .. } => {
            fs::remove_file(roots.roaming_appdata.join(STARTUP).join(name))
                .map_err(|err| format!("The file could not be deleted: {err}"))
        }
        AutostartCopy::Task { name, .. } => delete_task(&sources, name).map_err(|why| {
            format!(
                "Windows did not delete this task; it may need admin rights, which cclean does \
                 not use for it. {why}"
            )
        }),
    }
}

#[cfg(windows)]
fn run_values(path: &str) -> std::io::Result<Vec<AutostartEntry>> {
    run_values_at(winreg::enums::HKEY_CURRENT_USER, path)
}

/// The `Run` values below `path` of one hive, as 64-bit programs see it.
#[cfg(windows)]
pub(crate) fn run_values_at(
    hive: winreg::HKEY,
    path: &str,
) -> std::io::Result<Vec<AutostartEntry>> {
    use winreg::RegKey;
    use winreg::enums::{KEY_READ, KEY_WOW64_64KEY, RegType};

    let flags = KEY_READ | KEY_WOW64_64KEY;
    let key = match RegKey::predef(hive).open_subkey_with_flags(path, flags) {
        Ok(key) => key,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    let mut entries = Vec::new();
    for value in key.enum_values() {
        let (name, value) = value?;
        let value_type = match value.vtype {
            RegType::REG_SZ => RunValueType::Text,
            RegType::REG_EXPAND_SZ => RunValueType::ExpandText,
            _ => continue,
        };
        if name.is_empty() {
            continue;
        }
        let data = value.bytes.to_vec();
        let program = run_text(&data).and_then(|text| {
            command_program(&match value_type {
                RunValueType::Text => text,
                RunValueType::ExpandText => expand(&text),
            })
        });
        entries.push(AutostartEntry {
            copy: AutostartCopy::Run {
                name,
                value_type,
                data,
            },
            program,
        });
    }
    Ok(entries)
}

#[cfg(windows)]
fn run_text(data: &[u8]) -> Option<String> {
    let units: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|unit| *unit != 0)
        .collect();
    String::from_utf16(&units).ok()
}

#[cfg(windows)]
fn delete_run_value(path: &str, name: &str) -> std::io::Result<()> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};

    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(path, KEY_SET_VALUE)?
        .delete_value(name)
}

#[cfg(not(windows))]
fn run_values(_path: &str) -> std::io::Result<Vec<AutostartEntry>> {
    Ok(Vec::new())
}

#[cfg(not(windows))]
fn delete_run_value(_path: &str, _name: &str) -> std::io::Result<()> {
    Err(ErrorKind::Unsupported.into())
}

/// The shortcuts and scripts of the Startup folder.
fn startup_files(folder: &Path) -> std::io::Result<Vec<AutostartEntry>> {
    let listed = match fs::read_dir(folder) {
        Ok(listed) => listed,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    let mut entries = Vec::new();
    for file in listed {
        let file = file?;
        let Ok(name) = file.file_name().into_string() else {
            continue;
        };
        let extension = Path::new(&name)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        let Some(extension @ ("lnk" | "cmd")) = extension.as_deref() else {
            continue;
        };
        let meta = file.metadata()?;
        if !meta.is_file() || is_link(&meta) || meta.len() > LARGEST_STARTUP_FILE {
            continue;
        }
        let bytes = fs::read(file.path())?;
        let program = if extension == "lnk" {
            shortcut_program(&bytes)
        } else {
            std::str::from_utf8(&bytes).ok().and_then(script_program)
        };
        entries.push(AutostartEntry {
            copy: AutostartCopy::Startup { name, bytes },
            program,
        });
    }
    Ok(entries)
}

pub(super) fn tasks(sources: &Sources<'_>) -> std::io::Result<Vec<AutostartEntry>> {
    Ok(task_entries(&task_list(sources)?))
}

/// The tasks of all folders as `schtasks` writes them.
pub(crate) fn task_list(sources: &Sources<'_>) -> std::io::Result<String> {
    Ok(match sources {
        Sources::Pc { windows } => {
            // It writes in the code page of the console; what that garbles is left out.
            let output = schtasks(windows, &["/Query", "/XML"])?;
            String::from_utf8_lossy(&output).into_owned()
        }
        Sources::TestHome { home, .. } => match fs::read_to_string(home.join(TASKS_STAND_IN)) {
            Ok(text) => text,
            Err(err) if err.kind() == ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err),
        },
    })
}

fn delete_task(sources: &Sources<'_>, name: &str) -> Result<(), String> {
    check_one_task(name)?;
    match sources {
        Sources::Pc { windows } => schtasks(windows, &["/Delete", "/TN", name, "/F"])
            .map(drop)
            .map_err(|err| err.to_string()),
        Sources::TestHome { home, .. } => {
            check_not_denied(home, name)?;
            let path = home.join(TASKS_STAND_IN);
            let mut text = fs::read_to_string(&path).map_err(|err| err.to_string())?;
            let task = task_blocks(&text).find(|task| task.name == name);
            let whole = task.ok_or("It is not there.")?.whole;
            text.replace_range(whole, "");
            fs::write(&path, text).map_err(|err| err.to_string())
        }
    }
}

/// Turns a task on or off. An error is what Windows says.
pub(crate) fn switch_task(sources: &Sources<'_>, name: &str, on: bool) -> Result<(), String> {
    check_one_task(name)?;
    match sources {
        Sources::Pc { windows } => {
            let to = if on { "/ENABLE" } else { "/DISABLE" };
            schtasks(windows, &["/Change", "/TN", name, to])
                .map(drop)
                .map_err(|err| err.to_string())
        }
        Sources::TestHome { home, .. } => {
            check_not_denied(home, name)?;
            let path = home.join(TASKS_STAND_IN);
            // The copy with admin rights gets here too, and a link could lead it out of the test home.
            let real = fs::canonicalize(&path).map_err(|err| err.to_string())?;
            let real_home = fs::canonicalize(home).map_err(|err| err.to_string())?;
            if !real.starts_with(real_home) {
                return Err("The task list is not in the test home.".to_owned());
            }
            let mut text = fs::read_to_string(&real).map_err(|err| err.to_string())?;
            let task = task_blocks(&text).find(|task| task.name == name);
            let whole = task.ok_or("It is not there.")?.whole;
            let switched = with_switch(&text[whole.clone()], on).ok_or("It has no settings.")?;
            text.replace_range(whole, &switched);
            fs::write(&real, text).map_err(|err| err.to_string())
        }
    }
}

/// `task` with its settings on or off, as Windows writes them. `None` without settings.
fn with_switch(task: &str, on: bool) -> Option<String> {
    const OPEN: &str = "<Settings>";
    let (before, rest) = task.split_once(OPEN)?;
    let (settings, after) = rest.split_once("</Settings>")?;
    let settings = settings
        .replace("<Enabled>true</Enabled>", "")
        .replace("<Enabled>false</Enabled>", "");
    Some(format!(
        "{before}{OPEN}<Enabled>{on}</Enabled>{settings}</Settings>{after}"
    ))
}

fn check_one_task(name: &str) -> Result<(), String> {
    // A star would stand for every task.
    if !name.starts_with('\\') || name.contains(['*', '?']) {
        return Err(format!("{name} is no name of one task."));
    }
    Ok(())
}

fn check_not_denied(home: &Path, name: &str) -> Result<(), String> {
    let denied = fs::read_to_string(home.join(DENIED_STAND_IN)).unwrap_or_default();
    if denied.lines().any(|line| line.trim() == name) {
        return Err("ERROR: Access is denied.".to_owned());
    }
    Ok(())
}

/// What the program of Windows for tasks prints. A failure carries what it says.
pub(super) fn schtasks(windows: &Path, arguments: &[&str]) -> std::io::Result<Vec<u8>> {
    let output = Command::new(windows.join(r"System32\schtasks.exe"))
        .args(arguments)
        .stdin(Stdio::null())
        .output()?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let said = String::from_utf8_lossy(&output.stderr);
    Err(std::io::Error::other(said.trim().to_owned()))
}

struct TaskBlock<'a> {
    name: &'a str,
    /// From the comment with the name to the end of the task.
    whole: Range<usize>,
    xml: &'a str,
}

/// Each task of the list comes after a comment with its name.
fn task_blocks(text: &str) -> impl Iterator<Item = TaskBlock<'_>> {
    const OPEN: &str = "<!-- ";
    const CLOSE: &str = " -->";
    const END: &str = "</Task>";
    text.match_indices(OPEN).filter_map(|(start, _)| {
        let after = &text[start + OPEN.len()..];
        let (name, rest) = after.split_once(CLOSE)?;
        let length = rest.find(END)? + END.len();
        let xml_start = text.len() - rest.len();
        // The comment of a task without an end would reach into the next one.
        let xml = &rest[..length];
        (name.starts_with('\\') && !xml.contains(OPEN)).then(|| TaskBlock {
            name,
            whole: start..xml_start + length,
            xml: xml.trim(),
        })
    })
}

fn is_garbled(task: &TaskBlock<'_>) -> bool {
    task.name.contains('\u{FFFD}') || task.xml.contains('\u{FFFD}')
}

/// The name and the part of the list of each task that `task_entries` leaves out.
pub(crate) fn unread_tasks(text: &str) -> Vec<(&str, &str)> {
    let read: HashSet<usize> = task_blocks(text)
        .filter(|task| !is_garbled(task))
        .map(|task| task.whole.start)
        .collect();
    let starts: Vec<usize> = text
        .match_indices("<!-- \\")
        .map(|(start, _)| start)
        .collect();
    let ends = starts.iter().skip(1).copied().chain([text.len()]);
    starts
        .iter()
        .zip(ends)
        .filter(|(start, _)| !read.contains(start))
        .map(|(&start, end)| {
            let part = &text[start + "<!-- ".len()..end];
            part.split_once(" -->").unwrap_or((part, ""))
        })
        .collect()
}

pub(crate) fn task_entries(text: &str) -> Vec<AutostartEntry> {
    task_blocks(text)
        .filter(|task| !is_garbled(task))
        .map(|task| AutostartEntry {
            copy: AutostartCopy::Task {
                name: task.name.to_owned(),
                xml: task.xml.to_owned(),
            },
            program: task_program(task.xml),
        })
        .collect()
}

/// The program of a task that does nothing but start one.
fn task_program(xml: &str) -> Option<PathBuf> {
    let does_more = ["<ComHandler", "<SendEmail", "<ShowMessage"]
        .iter()
        .any(|other| xml.contains(other));
    if does_more || xml.matches("<Exec>").count() != 1 {
        return None;
    }
    let command = element(xml, "Command")?;
    let arguments = element(xml, "Arguments").unwrap_or_default();
    let command = command.trim().trim_matches('"');
    command_program(&expand(&format!("\"{command}\" {arguments}")))
}

fn element(xml: &str, name: &str) -> Option<String> {
    let (_, rest) = xml.split_once(&format!("<{name}>"))?;
    let (text, _) = rest.split_once(&format!("</{name}>"))?;
    // Letters written by number are not read, so such a text is not clear.
    (!text.contains("&#")).then(|| {
        text.replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&")
    })
}

/// `text` with the `%NAME%` of the environment filled in.
fn expand(text: &str) -> String {
    let mut parts = text.split('%').peekable();
    let mut expanded = parts.next().unwrap_or_default().to_owned();
    while let Some(part) = parts.next() {
        let value = parts.peek().and_then(|_| variable(part));
        match value {
            Some(value) => {
                expanded.push_str(&value);
                expanded.push_str(parts.next().unwrap_or_default());
            }
            None => {
                expanded.push('%');
                expanded.push_str(part);
            }
        }
    }
    expanded
}

/// Decides whether an entry is a part of Windows, also in the copy with admin rights, and a user can
/// set variables for that one too. So the Windows folder does not come from the environment.
fn variable(name: &str) -> Option<String> {
    let is_windows = ["windir", "SystemRoot"]
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known));
    if is_windows && let Ok(windows) = system_root() {
        return windows.into_os_string().into_string().ok();
    }
    std::env::var(name).ok()
}

/// The program that a command text starts. For a program that runs other things it is the only
/// program that its arguments name.
fn command_program(text: &str) -> Option<PathBuf> {
    let text = text.trim();
    let (first, rest) = if let Some(quoted) = text.strip_prefix('"') {
        quoted.split_once('"')?
    } else {
        let end = path_at(text, char::is_whitespace)
            .map(str::len)
            .or_else(|| text.find(char::is_whitespace))
            .unwrap_or(text.len());
        text.split_at(end)
    };
    if is_wrapper(first) {
        if rest.contains(['&', '|']) {
            return None;
        }
        return only_program(paths_in(rest, ends_a_path));
    }
    let is_whole = path_at(first, char::is_whitespace).is_some_and(|path| path == first);
    is_whole.then(|| clear_path(first)).flatten()
}

/// A script that does one thing: starting a program.
pub(crate) fn script_program(text: &str) -> Option<PathBuf> {
    let mut lines = text
        .lines()
        .map(|line| line.trim().trim_start_matches('@').trim())
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            let first = lower.split_whitespace().next().unwrap_or_default();
            !(first.is_empty()
                || first.starts_with("::")
                || ["rem", "cd", "exit", "setlocal", "endlocal"].contains(&first)
                || lower == "echo off")
        });
    let line = lines.next()?;
    if lines.next().is_some() || line.contains(['&', '|']) {
        return None;
    }
    command_program(&expand(line))
}

/// A shortcut is a binary file, so the program is the only one whose path stands in its bytes,
/// one byte or two for each letter.
pub(crate) fn shortcut_program(bytes: &[u8]) -> Option<PathBuf> {
    let narrow: String = bytes
        .iter()
        .map(|&byte| match byte {
            0..=127 => char::from(byte),
            _ => char::REPLACEMENT_CHARACTER,
        })
        .collect();
    let wide = |from: usize| -> String {
        let units = bytes
            .get(from..)
            .unwrap_or_default()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair));
        char::decode_utf16(units)
            .map(|letter| letter.unwrap_or('\0'))
            .collect()
    };
    let texts = [narrow, wide(0), wide(1)];
    // Behind a path can stand the length of the next text, which may look like any letter.
    let ends = |next: char| !['\\', '.'].contains(&next);
    only_program(texts.iter().flat_map(|text| paths_in(text, ends)))
}

/// The one program among `paths`, however the case of its letters is written.
fn only_program<'a>(paths: impl IntoIterator<Item = &'a str>) -> Option<PathBuf> {
    let mut only: Option<&str> = None;
    for path in paths.into_iter().filter(|path| !is_wrapper(path)) {
        if path.contains(char::REPLACEMENT_CHARACTER)
            || only.is_some_and(|only| only.to_lowercase() != path.to_lowercase())
        {
            return None;
        }
        only = Some(path);
    }
    clear_path(only?)
}

/// A full path that can be read in one way only.
fn clear_path(path: &str) -> Option<PathBuf> {
    // Without quotes, a file that ends at a blank would be the program and the rest arguments.
    let starts_elsewhere = path.match_indices(' ').any(|(at, _)| {
        let start = &path[..at];
        Path::new(start).is_file() || Path::new(&format!("{start}.exe")).is_file()
    });
    let path = Path::new(path);
    let goes_up = path.components().any(|part| part == Component::ParentDir);
    (!starts_elsewhere && !goes_up).then(|| path.to_path_buf())
}

fn is_wrapper(program: &str) -> bool {
    let name = program.rsplit(['\\', '/']).next().unwrap_or_default();
    let mut name = name.to_ascii_lowercase();
    if !name.contains('.') {
        name.push_str(".exe");
    }
    RUNS_OTHER_THINGS.contains(&name.as_str()) || ["start.exe", "call.exe"].contains(&name.as_str())
}

fn ends_a_path(next: char) -> bool {
    next.is_whitespace() || [',', ';', '\'', ')'].contains(&next)
}

/// The full path of a program at the start of `text`: up to the first extension of a program
/// after which `ends` accepts the letter, or nothing comes.
fn path_at(text: &str, ends: impl Fn(char) -> bool) -> Option<&str> {
    if !is_full_path(text) {
        return None;
    }
    let length = text
        .char_indices()
        .skip(2)
        .find(|(_, letter)| letter.is_control() || "\"<>|*?:".contains(*letter))
        .map_or(text.len(), |(at, _)| at);
    let segment = &text[..length];
    let end = segment.match_indices('.').find_map(|(dot, _)| {
        let rest = &segment.as_bytes()[dot + 1..];
        PROGRAM_EXTENSIONS.iter().find_map(|extension| {
            let found = rest.get(..extension.len())?;
            let end = dot + 1 + extension.len();
            (found.eq_ignore_ascii_case(extension.as_bytes())
                && segment[end..].chars().next().is_none_or(&ends))
            .then_some(end)
        })
    })?;
    Some(&segment[..end])
}

/// Every full path of a program that stands in `text`.
fn paths_in(text: &str, ends: impl Fn(char) -> bool + Copy) -> impl Iterator<Item = &str> {
    text.match_indices(':').filter_map(move |(colon, _)| {
        let start = text.get(colon.checked_sub(1)?..)?;
        path_at(start, ends)
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn program(text: &str) -> Option<String> {
        command_program(text).map(|path| path.display().to_string())
    }

    #[test]
    fn a_command_gives_its_program_also_when_it_is_wrapped() {
        for (text, wanted) in [
            (r"C:\Apps\My Tool\a.exe --hidden", r"C:\Apps\My Tool\a.exe"),
            (r#""C:\Apps\a.exe" "C:\Other\b.exe""#, r"C:\Apps\a.exe"),
            (
                r#""C:\WINDOWS\System32\conhost.exe" --headless "C:\Apps\mmagnet.exe" sweep"#,
                r"C:\Apps\mmagnet.exe",
            ),
            (r#"cmd /c start "" /min "C:\Apps\a.exe""#, r"C:\Apps\a.exe"),
            (r"wscript.exe //B C:\Apps\run.vbs", r"C:\Apps\run.vbs"),
        ] {
            assert_eq!(program(text).as_deref(), Some(wanted), "{text}");
        }
        for text in [
            "a.exe",
            r"C:\Apps\folder",
            r"rundll32.exe C:\Apps\a.dll,Start",
            r"cmd /c C:\Apps\a.exe & C:\Other\b.exe",
            r#"cmd /c "C:\Apps\a.exe" "C:\Other\b.exe""#,
            r"C:\Apps\..\Other\a.exe",
        ] {
            assert_eq!(program(text), None, "{text}");
        }
    }

    #[test]
    fn a_script_counts_only_when_it_does_one_thing() {
        let one = "@echo off\r\nrem note\r\nstart \"\" \"C:\\Apps\\a.exe\" -x\r\n";
        assert_eq!(script_program(one), Some(PathBuf::from(r"C:\Apps\a.exe")));
        let two = "start \"\" \"C:\\Apps\\a.exe\"\r\npython job.py\r\n";
        assert_eq!(script_program(two), None);
    }

    /// Cut from the list of a real PC; these tasks are part of Windows.
    const LIST: &str = concat!(
        "\r\n<Tasks>\r\n\r\n",
        "<!-- \\Microsoft\\Windows\\AppID\\PolicyConverter -->\r\n",
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\r\n",
        "<Task version=\"1.2\">\r\r\n  <Triggers />\r\r\n",
        "  <Actions Context=\"LocalSystem\">\r\r\n    <Exec>\r\r\n",
        "      <Command>%windir%\\system32\\appidpolicyconverter.exe</Command>\r\r\n",
        "    </Exec>\r\r\n  </Actions>\r\r\n</Task>\r\n\r\n\r\n",
        "<!-- \\Microsoft\\Windows\\Application Experience\\Two -->\r\n",
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\r\n",
        "<Task version=\"1.6\">\r\r\n  <Actions Context=\"LocalSystem\">\r\r\n",
        "    <Exec>\r\r\n      <Command>%windir%\\system32\\compattelrunner.exe</Command>\r\r\n",
        "      <Arguments>-m:aeinv.dll -f:UpdateSoftwareInventoryW invsvc</Arguments>\r\r\n",
        "    </Exec>\r\r\n    <Exec>\r\r\n",
        "      <Command>%windir%\\system32\\compattelrunner.exe</Command>\r\r\n",
        "    </Exec>\r\r\n  </Actions>\r\r\n</Task>\r\n\r\n</Tasks>\r\n",
    );

    #[test]
    fn the_task_list_of_windows_is_read() {
        let entries = task_entries(LIST);
        let labels: Vec<String> = entries.iter().map(|entry| entry.copy.label()).collect();

        assert_eq!(
            labels,
            [
                r"Task: \Microsoft\Windows\AppID\PolicyConverter",
                r"Task: \Microsoft\Windows\Application Experience\Two",
            ]
        );
        let windows = std::env::var("windir").unwrap();
        let converter = format!(r"{windows}\system32\appidpolicyconverter.exe");
        assert_eq!(entries[0].program, Some(PathBuf::from(converter)));
        assert_eq!(entries[1].program, None, "two programs");
        let AutostartCopy::Task { xml, .. } = &entries[0].copy else {
            panic!("no task");
        };
        assert!(xml.starts_with("<?xml") && xml.ends_with("</Task>"));
    }
}
