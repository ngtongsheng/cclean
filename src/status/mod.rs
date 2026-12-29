//! How the PC is doing: a one-time look that changes nothing. The parts are read side by side, and
//! one that cannot be read is left empty.

mod disks;
mod findings;

use std::fs;
use std::path::Path;
use std::thread::{self, ScopedJoinHandle};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

pub use self::disks::{Health, Kind, PhysicalDisk};
pub use self::findings::{Finding, findings};
use crate::approve::Place;
use crate::disk::{Drive, fixed_drives};
use crate::elevate::waits_for_restart;
use crate::memory::memory_of_this_pc;
use crate::roots::Roots;
use crate::scan::find_items;
use crate::startup::{StartupState, list_startup};
use crate::target::{Approval, ApprovalRule, Group, Item, listed_targets};

/// What a test home says instead of Windows. Each part may be left out.
const STAND_IN: &str = "stand-ins/status.json";
const MOVED_STATE: &str = "CCLEAN_HOME is set, so it is not read.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub total_bytes: u64,
    pub available_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct StartupCount {
    pub on: usize,
    pub off: usize,
}

#[derive(Debug, Default, Serialize)]
pub struct Parts {
    /// Fixed drives only.
    pub drives: Option<Vec<Drive>>,
    pub disks: Option<Vec<PhysicalDisk>>,
    pub memory: Option<Memory>,
    pub startup: Option<StartupCount>,
    pub restart_pending: Option<bool>,
    pub power_plan: Option<String>,
    /// What `check` calls `free_bytes`.
    pub free_to_clean_bytes: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct Status {
    #[serde(flatten)]
    pub parts: Parts,
    /// The most serious first.
    pub findings: Vec<Finding>,
    /// Why each empty part is empty.
    #[serde(skip)]
    pub unread: Vec<String>,
}

/// The parts that only Windows can tell.
struct OfWindows {
    drives: Result<Vec<Drive>, String>,
    disks: Result<Vec<PhysicalDisk>, String>,
    memory: Result<Memory, String>,
    restart_pending: Result<bool, String>,
    power_plan: Result<String, String>,
}

#[derive(Default, Deserialize)]
struct StandIn {
    drives: Option<Vec<Drive>>,
    disks: Option<Vec<PhysicalDisk>>,
    memory: Option<Memory>,
    restart_pending: Option<bool>,
    power_plan: Option<String>,
}

pub fn read_status(roots: &Roots, place: &Place) -> Status {
    let (of_windows, startup, free) = thread::scope(|threads| {
        let startup = threads.spawn(|| startup_count(roots, place));
        let free = threads.spawn(|| Ok(free_to_clean(roots)));
        let of_windows = match place {
            Place::Pc => of_this_pc(threads),
            Place::TestHome(home) => of_test_home(home),
            Place::MovedState => of_moved_state(),
        };
        (of_windows, joined(startup), joined(free))
    });
    let mut unread = Vec::new();
    let parts = Parts {
        drives: keep("drives", of_windows.drives, &mut unread),
        disks: keep("disks", of_windows.disks, &mut unread),
        memory: keep("memory", of_windows.memory, &mut unread),
        startup: keep("startup", startup, &mut unread),
        restart_pending: keep("restart pending", of_windows.restart_pending, &mut unread),
        power_plan: keep("power plan", of_windows.power_plan, &mut unread),
        free_to_clean_bytes: keep("free to clean", free, &mut unread),
    };
    Status {
        findings: findings(&parts),
        parts,
        unread,
    }
}

/// What `run` would clean: the free items of the clean targets.
pub fn free_bytes(items: &[Item]) -> u64 {
    items
        .iter()
        .filter(|item| !item.unlisted && item.approval == Approval::Free)
        .filter(|item| {
            listed_targets().any(|target| target.id == item.target && target.group == Group::Clean)
        })
        .map(|item| item.bytes)
        .sum()
}

fn keep<T>(part: &str, read: Result<T, String>, unread: &mut Vec<String>) -> Option<T> {
    read.map_err(|why| unread.push(format!("{part}: {why}")))
        .ok()
}

fn joined<T>(part: ScopedJoinHandle<'_, Result<T, String>>) -> Result<T, String> {
    part.join()
        .unwrap_or_else(|_| Err("reading it broke off".to_owned()))
}

fn startup_count(roots: &Roots, place: &Place) -> Result<StartupCount, String> {
    if *place == Place::MovedState {
        return Err(MOVED_STATE.to_owned());
    }
    let entries = list_startup(roots).entries;
    let on = entries
        .iter()
        .filter(|entry| entry.state == StartupState::On)
        .count();
    Ok(StartupCount {
        on,
        off: entries.len() - on,
    })
}

fn free_to_clean(roots: &Roots) -> u64 {
    // A target that always asks has nothing free, so it is not looked for.
    let ids: Vec<&str> = listed_targets()
        .filter(|target| target.group == Group::Clean)
        .filter(|target| !matches!(target.rule, ApprovalRule::Ask(_)))
        .map(|target| target.id)
        .collect();
    free_bytes(&find_items(roots, &ids, SystemTime::now(), |_| {}).items)
}

fn drives() -> Result<Vec<Drive>, String> {
    fixed_drives().ok_or_else(|| "Windows did not list them.".to_owned())
}

fn memory() -> Result<Memory, String> {
    let (total_bytes, available_bytes) = memory_of_this_pc().map_err(|err| err.to_string())?;
    Ok(Memory {
        total_bytes,
        available_bytes,
    })
}

fn of_this_pc<'scope>(threads: &'scope thread::Scope<'scope, '_>) -> OfWindows {
    let disks = threads.spawn(disks::physical_disks);
    OfWindows {
        drives: drives(),
        memory: memory(),
        restart_pending: waits_for_restart().map_err(|err| err.to_string()),
        power_plan: power_plan(),
        disks: joined(disks),
    }
}

/// Drives and memory are those of this PC unless the stand-in has them.
fn of_test_home(home: &Path) -> OfWindows {
    let (stand_in, why) = match stand_in(home) {
        Ok(stand_in) => (stand_in, format!("{STAND_IN} does not say it.")),
        Err(why) => (StandIn::default(), why),
    };
    OfWindows {
        drives: stand_in.drives.map_or_else(drives, Ok),
        disks: stand_in.disks.ok_or_else(|| why.clone()),
        memory: stand_in.memory.map_or_else(memory, Ok),
        restart_pending: stand_in.restart_pending.ok_or_else(|| why.clone()),
        power_plan: stand_in.power_plan.ok_or(why),
    }
}

fn stand_in(home: &Path) -> Result<StandIn, String> {
    let text =
        fs::read_to_string(home.join(STAND_IN)).map_err(|err| format!("{STAND_IN}: {err}"))?;
    serde_json::from_str(&text).map_err(|err| format!("{STAND_IN}: {err}"))
}

/// Neither a program of Windows nor a key of this PC is read.
fn of_moved_state() -> OfWindows {
    OfWindows {
        drives: drives(),
        disks: Err(MOVED_STATE.to_owned()),
        memory: memory(),
        restart_pending: Err(MOVED_STATE.to_owned()),
        power_plan: Err(MOVED_STATE.to_owned()),
    }
}

#[cfg(windows)]
fn power_plan() -> Result<String, String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;

    const SCHEMES: &str = r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes";
    let read = || -> std::io::Result<String> {
        let schemes = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(SCHEMES)?;
        let active: String = schemes.get_value("ActivePowerScheme")?;
        schemes.open_subkey(active)?.get_value("FriendlyName")
    };
    read()
        .map(|name| plan_name(&name).to_owned())
        .map_err(|err| err.to_string())
}

#[cfg(not(windows))]
fn power_plan() -> Result<String, String> {
    Err("this works only on Windows".to_owned())
}

/// A plan of Windows is named `@<file>,<number>,<name>`, one of a person only by its name.
#[cfg(any(windows, test))]
fn plan_name(friendly: &str) -> &str {
    match friendly.strip_prefix('@') {
        Some(resource) => resource.rsplit_once(',').map_or(friendly, |(_, name)| name),
        None => friendly,
    }
}

#[cfg(test)]
mod tests {
    use super::plan_name;

    #[test]
    fn the_name_of_a_power_plan_is_behind_the_last_comma() {
        let windows = r"@%SystemRoot%\system32\powrprof.dll,-15,Balanced";
        assert_eq!(plan_name(windows), "Balanced");
        assert_eq!(plan_name("Quiet, at night"), "Quiet, at night");
    }
}
