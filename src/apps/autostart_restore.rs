//! Puts an autostart entry back as its copy has it, only where nothing with its name is. The copy
//! comes from the file of a run, so its name is checked again.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::Path;

use super::autostart::{
    AutostartCopy, DENIED_STAND_IN, RunValueType, STARTUP, Sources, TASKS_STAND_IN, schtasks,
    sources, tasks,
};
use super::write_down;
use crate::roots::Roots;

/// What is where the entry was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spot {
    Free,
    /// The entry itself.
    Same,
    /// Something else with its name.
    Taken,
}

/// An error is a sentence for a person.
pub(crate) fn look_at_autostart(roots: &Roots, entry: &AutostartCopy) -> Result<Spot, String> {
    check_name(entry)?;
    let sources = sources(roots).ok_or("Autostart entries are not changed here.")?;
    let looked = match entry {
        AutostartCopy::Run {
            name,
            value_type,
            data,
        } => look_at_value(&sources.run_key(), name, *value_type, data),
        AutostartCopy::Startup { name, bytes } => {
            look_at_file(&roots.roaming_appdata.join(STARTUP).join(name), bytes)
        }
        AutostartCopy::Task { name, xml } => tasks(&sources).map(|there| {
            let same_name = |it: &AutostartCopy| match it {
                AutostartCopy::Task { name: other, .. } => {
                    other.to_lowercase() == name.to_lowercase()
                }
                _ => false,
            };
            match there.iter().find(|it| same_name(&it.copy)) {
                None => Spot::Free,
                Some(it) if matches!(&it.copy, AutostartCopy::Task { xml: now, .. } if now == xml) => {
                    Spot::Same
                }
                Some(_) => Spot::Taken,
            }
        }),
    };
    looked.map_err(|err| format!("It could not be looked up: {err}"))
}

/// Writes the entry where nothing with its name is. An error is a sentence for a person.
pub(crate) fn restore_autostart(roots: &Roots, entry: &AutostartCopy) -> Result<(), String> {
    check_name(entry)?;
    let sources = sources(roots).ok_or("Autostart entries are not changed here.")?;
    match entry {
        AutostartCopy::Run {
            name,
            value_type,
            data,
        } => set_run_value(&sources.run_key(), name, *value_type, data)
            .map_err(|err| format!("The Run value could not be written: {err}")),
        AutostartCopy::Startup { name, bytes } => {
            let folder = roots.roaming_appdata.join(STARTUP);
            fs::create_dir_all(&folder)
                .and_then(|()| write_new(&folder.join(name), bytes))
                .map_err(|err| format!("The file could not be written: {err}"))
        }
        AutostartCopy::Task { name, xml } => {
            create_task(roots, &sources, name, xml).map_err(|why| {
                format!(
                    "Windows did not create this task; it may need admin rights, which cclean \
                     does not use for it. {why}"
                )
            })
        }
    }
}

/// The names that reading an entry can give, and nothing that leads elsewhere.
fn check_name(entry: &AutostartCopy) -> Result<(), String> {
    let is_good = match entry {
        AutostartCopy::Run { name, .. } => !name.is_empty() && !name.contains('\0'),
        AutostartCopy::Startup { name, .. } => {
            let extension = Path::new(name)
                .extension()
                .and_then(|extension| extension.to_str());
            !name.contains(['\\', '/', ':', '\0'])
                && extension.is_some_and(|extension| {
                    ["lnk", "cmd"]
                        .iter()
                        .any(|read| extension.eq_ignore_ascii_case(read))
                })
        }
        AutostartCopy::Task { name, xml } => {
            // A star would stand for every task.
            name.strip_prefix('\\').is_some_and(|path| {
                path.split('\\')
                    .all(|part| !["", ".", ".."].contains(&part))
            }) && !name.contains(['*', '?', '/', '\0'])
                && !name.contains("-->")
                && xml.ends_with("</Task>")
                && !xml.contains("<!-- ")
        }
    };
    if is_good {
        Ok(())
    } else {
        Err("The run has no name or content that an autostart entry can have.".to_owned())
    }
}

fn look_at_file(path: &Path, bytes: &[u8]) -> std::io::Result<Spot> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(Spot::Free),
        Err(err) => Err(err),
        Ok(found) if found.is_file() && fs::read(path)? == bytes => Ok(Spot::Same),
        Ok(_) => Ok(Spot::Taken),
    }
}

fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)
}

fn create_task(roots: &Roots, sources: &Sources<'_>, name: &str, xml: &str) -> Result<(), String> {
    let state = roots.state.as_ref().ok_or("cclean has no folder here.")?;
    let file = state
        .path()
        .join(format!("task-{}.xml", std::process::id()));
    let file_name = file.to_str().ok_or("Its folder has an unreadable name.")?;
    let arguments = ["/Create", "/TN", name, "/XML", file_name];
    match sources {
        Sources::Pc { windows } => {
            // UTF-16 with a byte order mark, which is what schtasks takes.
            let bytes: Vec<u8> = std::iter::once(0xFEFF)
                .chain(xml.encode_utf16())
                .flat_map(u16::to_le_bytes)
                .collect();
            // Left over from a run that was cut off.
            let _ = fs::remove_file(&file);
            write_new(&file, &bytes).map_err(|err| err.to_string())?;
            // Without /F it never replaces a task.
            let made = schtasks(windows, &arguments);
            // A file that stays behind does no harm and is written over next time.
            let _ = fs::remove_file(&file);
            made.map(drop).map_err(|err| err.to_string())
        }
        Sources::TestHome { home, .. } => {
            write_down(
                &format!("schtasks.exe /Create /TN {name} /XML {file_name}"),
                home,
            )
            .map_err(|err| err.to_string())?;
            let denied = fs::read_to_string(home.join(DENIED_STAND_IN)).unwrap_or_default();
            if denied.lines().any(|line| line.trim() == name) {
                return Err("ERROR: Access is denied.".to_owned());
            }
            let mut list = OpenOptions::new()
                .create(true)
                .append(true)
                .open(home.join(TASKS_STAND_IN))
                .map_err(|err| err.to_string())?;
            write!(list, "\n<!-- {name} -->\n{xml}\n").map_err(|err| err.to_string())
        }
    }
}

#[cfg(windows)]
fn look_at_value(
    path: &str,
    name: &str,
    value_type: RunValueType,
    data: &[u8],
) -> std::io::Result<Spot> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(path);
    match key.and_then(|key| key.get_raw_value(name)) {
        Ok(found) if found.vtype == reg_type(value_type) && *found.bytes == *data => Ok(Spot::Same),
        Ok(_) => Ok(Spot::Taken),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(Spot::Free),
        Err(err) => Err(err),
    }
}

#[cfg(windows)]
fn set_run_value(
    path: &str,
    name: &str,
    value_type: RunValueType,
    data: &[u8],
) -> std::io::Result<()> {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::{RegKey, RegValue};

    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path)?;
    let value = RegValue {
        bytes: data.into(),
        vtype: reg_type(value_type),
    };
    key.set_raw_value(name, &value)
}

#[cfg(windows)]
fn reg_type(value_type: RunValueType) -> winreg::enums::RegType {
    match value_type {
        RunValueType::Text => winreg::enums::RegType::REG_SZ,
        RunValueType::ExpandText => winreg::enums::RegType::REG_EXPAND_SZ,
    }
}

#[cfg(not(windows))]
fn look_at_value(_: &str, _: &str, _: RunValueType, _: &[u8]) -> std::io::Result<Spot> {
    Err(ErrorKind::Unsupported.into())
}

#[cfg(not(windows))]
fn set_run_value(_: &str, _: &str, _: RunValueType, _: &[u8]) -> std::io::Result<()> {
    Err(ErrorKind::Unsupported.into())
}
