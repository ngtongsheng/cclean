//! Reads each place from which Windows starts programs at sign-in, and the switch of each entry.
//! The entries themselves are read by the readers of `apps::autostart`.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use super::{StartupSource, folder};
use crate::apps::{
    AutostartCopy, STARTUP, Sources, sources, task_entries, task_list, unread_tasks,
};
use crate::roots::Roots;

const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

/// One entry before it is decided whether it is listed.
pub(super) struct Found {
    pub source: StartupSource,
    /// The part of the id behind the source.
    pub key: String,
    pub name: String,
    pub program: Option<PathBuf>,
    pub on: bool,
    pub changeable: bool,
    /// What is run, and for a task as whom.
    pub command: Vec<u8>,
}

#[derive(Default)]
pub(super) struct AllFound {
    pub entries: Vec<Found>,
    /// Sources, files and tasks that could not be read.
    pub unreadable: u64,
    /// Tasks of Windows that could not be read: left out, as all tasks of Windows are.
    pub unread_of_windows: u64,
}

/// The first byte of each `StartupApproved` value, by the name in lower case.
type Switches = HashMap<String, u8>;

/// What the `wanted` sources have.
pub(super) fn read(roots: &Roots, wanted: impl Fn(StartupSource) -> bool) -> AllFound {
    let mut all = AllFound::default();
    // With a moved state folder nothing is looked at.
    let Some(places) = sources(roots) else {
        return all;
    };
    let user_folder = roots.roaming_appdata.join(STARTUP);
    let pc_folder = roots.program_data.as_ref().map(|data| data.join(STARTUP));
    for source in [StartupSource::User, StartupSource::Pc, StartupSource::Pc32] {
        if wanted(source) {
            all.add(run_entries(&places, source));
        }
    }
    if wanted(StartupSource::Folder) {
        let found = folder_entries(&places, StartupSource::Folder, &user_folder, &mut all);
        all.add(found);
    }
    if wanted(StartupSource::PcFolder) {
        match pc_folder {
            Some(path) => {
                let found = folder_entries(&places, StartupSource::PcFolder, &path, &mut all);
                all.add(found);
            }
            None => all.unreadable += 1,
        }
    }
    if wanted(StartupSource::Task) {
        let found = logon_tasks(&places, &mut all);
        all.add(found);
    }
    if wanted(StartupSource::Store) {
        all.add(registry::store_entries(&places));
    }
    all
}

impl AllFound {
    fn add(&mut self, list: io::Result<Vec<Found>>) {
        match list {
            Ok(entries) => self.entries.extend(entries),
            Err(_) => self.unreadable += 1,
        }
    }
}

/// An entry that Windows switches with `StartupApproved`: no value and an even first byte are on.
fn switched(
    switches: &Switches,
    source: StartupSource,
    name: String,
    program: Option<PathBuf>,
    command: Vec<u8>,
) -> Found {
    let first = switches.get(&name.to_lowercase());
    Found {
        source,
        key: name.clone(),
        on: first.is_none_or(|byte| byte % 2 == 0),
        name,
        program,
        changeable: true,
        command,
    }
}

fn run_entries(places: &Sources<'_>, source: StartupSource) -> io::Result<Vec<Found>> {
    let entries = registry::run_values(places, source)?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let switches = registry::switches(places, source)?;
    let found = entries.into_iter().filter_map(|entry| {
        let AutostartCopy::Run {
            name,
            value_type,
            data,
        } = entry.copy
        else {
            return None;
        };
        let mut command = vec![value_type as u8];
        command.extend(data);
        Some(switched(&switches, source, name, entry.program, command))
    });
    Ok(found.collect())
}

fn folder_entries(
    places: &Sources<'_>,
    source: StartupSource,
    path: &Path,
    all: &mut AllFound,
) -> io::Result<Vec<Found>> {
    let folder = folder::read(path)?;
    all.unreadable += folder.unreadable;
    if folder.files.is_empty() {
        return Ok(Vec::new());
    }
    let switches = registry::switches(places, source)?;
    let found = folder
        .files
        .into_iter()
        .map(|file| switched(&switches, source, file.name, file.program, file.content));
    Ok(found.collect())
}

/// The tasks with a logon trigger. A task is off when its settings say so; a trigger has a switch
/// of its own, which does not count.
fn logon_tasks(places: &Sources<'_>, all: &mut AllFound) -> io::Result<Vec<Found>> {
    let text = task_list(places)?;
    for (name, part) in unread_tasks(&text) {
        // A part that is cut off may have lost its trigger.
        if part.contains("<LogonTrigger") || !part.contains("</Task>") {
            if super::is_task_of_windows(name) {
                all.unread_of_windows += 1;
            } else {
                all.unreadable += 1;
            }
        }
    }
    let found = task_entries(&text).into_iter().filter_map(|entry| {
        let AutostartCopy::Task { name, xml } = entry.copy else {
            return None;
        };
        if !xml.contains("<LogonTrigger") {
            return None;
        }
        let off = section(&xml, "Settings").contains("<Enabled>false</Enabled>");
        let command = [section(&xml, "Principals"), section(&xml, "Actions")].concat();
        Some(Found {
            source: StartupSource::Task,
            key: name.clone(),
            name,
            program: entry.program,
            on: !off,
            changeable: true,
            command: command.into_bytes(),
        })
    });
    Ok(found.collect())
}

/// The element `name` of a task with all that is in it, or nothing.
fn section<'a>(xml: &'a str, name: &str) -> &'a str {
    let end = format!("</{name}>");
    let start = [format!("<{name}>"), format!("<{name} ")]
        .iter()
        .find_map(|open| xml.find(open));
    start
        .and_then(|start| {
            let length = xml[start..].find(&end)? + end.len();
            Some(&xml[start..start + length])
        })
        .unwrap_or_default()
}

#[cfg(windows)]
pub(super) mod registry {
    use std::io;

    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, RegType,
    };
    use winreg::{HKEY, RegKey};

    use super::{APPROVED, Found, StartupSource, Switches};
    use crate::apps::{Sources, run_values_at};

    const PC_RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const PC_RUN_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
    const STORE_TASKS: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

    /// The real key, or its stand-in below `HKCU` or `HKLM` of the test key.
    fn place(places: &Sources<'_>, hive: HKEY, path: &str) -> (HKEY, String) {
        match places {
            Sources::Pc { .. } => (hive, path.to_owned()),
            Sources::TestHome { key, .. } => {
                let below = if hive == HKEY_LOCAL_MACHINE {
                    "HKLM"
                } else {
                    "HKCU"
                };
                (HKEY_CURRENT_USER, format!(r"{key}\{below}\{path}"))
            }
        }
    }

    /// `None` when the key is not there.
    fn open(hive: HKEY, path: &str) -> io::Result<Option<RegKey>> {
        present(RegKey::predef(hive).open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY))
    }

    fn present<T>(found: io::Result<T>) -> io::Result<Option<T>> {
        match found {
            Ok(found) => Ok(Some(found)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) fn run_values(
        places: &Sources<'_>,
        source: StartupSource,
    ) -> io::Result<Vec<crate::apps::AutostartEntry>> {
        let (hive, path) = match source {
            StartupSource::Pc => place(places, HKEY_LOCAL_MACHINE, PC_RUN),
            StartupSource::Pc32 => place(places, HKEY_LOCAL_MACHINE, PC_RUN_32),
            _ => (HKEY_CURRENT_USER, places.run_key()),
        };
        run_values_at(hive, &path)
    }

    /// The key with the switches of `source`. `None` when Windows switches it in another way.
    pub(in crate::startup) fn switch_key(
        places: &Sources<'_>,
        source: StartupSource,
    ) -> Option<(HKEY, String)> {
        let (hive, list) = match source {
            StartupSource::User => (HKEY_CURRENT_USER, "Run"),
            StartupSource::Folder => (HKEY_CURRENT_USER, "StartupFolder"),
            StartupSource::Pc => (HKEY_LOCAL_MACHINE, "Run"),
            StartupSource::Pc32 => (HKEY_LOCAL_MACHINE, "Run32"),
            StartupSource::PcFolder => (HKEY_LOCAL_MACHINE, "StartupFolder"),
            StartupSource::Store | StartupSource::Task => return None,
        };
        Some(place(places, hive, &format!(r"{APPROVED}\{list}")))
    }

    /// The key that has `<family>\<task>` for each startup task of a Store app.
    pub(in crate::startup) fn store_key(places: &Sources<'_>) -> (HKEY, String) {
        place(places, HKEY_CURRENT_USER, STORE_TASKS)
    }

    pub(super) fn switches(places: &Sources<'_>, source: StartupSource) -> io::Result<Switches> {
        let mut switches = Switches::new();
        let Some((hive, path)) = switch_key(places, source) else {
            return Ok(switches);
        };
        if let Some(key) = open(hive, &path)? {
            for value in key.enum_values() {
                let (name, value) = value?;
                if let Some(first) = value.bytes.first() {
                    switches.insert(name.to_lowercase(), *first);
                }
            }
        }
        Ok(switches)
    }

    /// Each key with a `State` number is a startup task: 0 and 1 off, 2 on, 3 off and 4 on by
    /// policy.
    pub(super) fn store_entries(places: &Sources<'_>) -> io::Result<Vec<Found>> {
        let (hive, path) = store_key(places);
        let mut found = Vec::new();
        let Some(families) = open(hive, &path)? else {
            return Ok(found);
        };
        for family in families.enum_keys() {
            let family = family?;
            let Some(tasks) = present(families.open_subkey(&family))? else {
                continue;
            };
            for task in tasks.enum_keys() {
                let task = task?;
                let Some(key) = present(tasks.open_subkey(&task))? else {
                    continue;
                };
                let Some(value) = present(key.get_raw_value("State"))? else {
                    continue;
                };
                let Ok(bytes) = <[u8; 4]>::try_from(&*value.bytes) else {
                    continue;
                };
                if value.vtype != RegType::REG_DWORD {
                    continue;
                }
                let state = u32::from_le_bytes(bytes);
                let id = format!("{family}/{task}");
                let name = family.rsplit_once('_').map_or(&*family, |(name, _)| name);
                found.push(Found {
                    source: StartupSource::Store,
                    name: name.to_owned(),
                    program: None,
                    on: state == 2 || state == 4,
                    changeable: state <= 2,
                    command: id.clone().into_bytes(),
                    key: id,
                });
            }
        }
        Ok(found)
    }
}

#[cfg(not(windows))]
mod registry {
    use std::io;

    use super::{Found, StartupSource, Switches};
    use crate::apps::{AutostartEntry, Sources};

    pub(super) fn run_values(
        _places: &Sources<'_>,
        _source: StartupSource,
    ) -> io::Result<Vec<AutostartEntry>> {
        Ok(Vec::new())
    }

    pub(super) fn switches(_places: &Sources<'_>, _source: StartupSource) -> io::Result<Switches> {
        Ok(Switches::new())
    }

    pub(super) fn store_entries(_places: &Sources<'_>) -> io::Result<Vec<Found>> {
        Ok(Vec::new())
    }
}
