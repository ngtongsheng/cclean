//! The running processes: whose program each is, its parent and its working set.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use sysinfo::{MemoryRefreshKind, Pid, ProcessRefreshKind, RefreshKind, System, UpdateKind};

use crate::approve::Place;
use crate::approve::launch::run_script;
use crate::models::ProcessError;

/// The processes of a test home, one per line: `<id>|<parent>|<path or name>|<bytes>`, with
/// `|stays` at the end for one that does not close.
const STAND_IN: &str = "stand-ins/processes.txt";
/// WSL is a process of Windows without a path.
const WSL_PROCESS: &str = "vmmemWSL";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Process {
    pub id: u32,
    pub parent: Option<u32>,
    /// The full path, or only a name when Windows does not tell the path.
    pub program: PathBuf,
    pub bytes: u64,
    /// In seconds since 1970, 0 when Windows does not tell it. With the id it names one process,
    /// because Windows gives the id of an ended process to a new one.
    pub started: u64,
}

impl Process {
    pub fn is_same(&self, other: &Self) -> bool {
        self.id == other.id && self.started == other.started
    }

    pub fn is_wsl(&self) -> bool {
        self.program.as_os_str().eq_ignore_ascii_case(WSL_PROCESS)
    }
}

/// All processes. With a moved state folder nothing is listed.
pub(crate) fn processes(place: &Place) -> Result<Vec<Process>, ProcessError> {
    match place {
        Place::Pc => processes_of_this_pc(),
        Place::TestHome(home) => {
            let lines = stand_in(home)?;
            Ok(lines.into_iter().map(|(process, _)| process).collect())
        }
        Place::MovedState => Ok(Vec::new()),
    }
}

/// The process of this cclean. In a test home it is the one with the name `cclean`.
pub(crate) fn own_process<'a>(place: &Place, processes: &'a [Process]) -> Option<&'a Process> {
    processes.iter().find(|process| match place {
        Place::TestHome(_) => process
            .program
            .file_stem()
            .is_some_and(|name| name.eq_ignore_ascii_case("cclean")),
        Place::Pc | Place::MovedState => process.id == std::process::id(),
    })
}

/// All memory of the PC and what of it is available, in bytes.
pub(crate) fn memory_of_this_pc() -> Result<(u64, u64), ProcessError> {
    let system = System::new_with_specifics(
        RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram()),
    )
    .map_err(|err| ProcessError(err.to_string()))?;
    match system.total_memory() {
        0 => Err(ProcessError("the size of the memory is unknown".to_owned())),
        total => Ok((total, system.available_memory())),
    }
}

fn processes_of_this_pc() -> Result<Vec<Process>, ProcessError> {
    let system = System::new_with_specifics(
        RefreshKind::nothing().with_processes(
            ProcessRefreshKind::nothing()
                .with_exe(UpdateKind::Always)
                .with_memory(),
        ),
    )
    .map_err(|err| ProcessError(err.to_string()))?;
    // This process runs, so an empty list was not read.
    if system.processes().is_empty() {
        return Err(ProcessError("it is empty".to_owned()));
    }
    Ok(system
        .processes()
        .values()
        .map(|process| Process {
            id: process.pid().as_u32(),
            parent: process.parent().map(Pid::as_u32),
            program: process
                .exe()
                .filter(|path| !path.as_os_str().is_empty())
                .map_or_else(|| PathBuf::from(process.name()), Path::to_path_buf),
            bytes: process.memory(),
            started: process.start_time(),
        })
        .collect())
}

/// WSL belongs to another user of Windows, which can keep its working set from us. PowerShell
/// reads it from the list of all processes, for which no rights are needed.
pub(crate) fn wsl_bytes(process: &Process, place: &Place) -> u64 {
    if process.bytes > 0 || *place != Place::Pc {
        return process.bytes;
    }
    let script = format!(
        "[Console]::Out.Write((Microsoft.PowerShell.Management\\Get-Process \
         -Name {WSL_PROCESS}).WorkingSet64)"
    );
    // Without an answer the size stays 0, and WSL can still be closed.
    run_script(&script, &[])
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// Each process of a test home, and whether it stays when it is asked to close.
pub(super) fn stand_in(home: &Path) -> Result<Vec<(Process, bool)>, ProcessError> {
    let text = match fs::read_to_string(home.join(STAND_IN)) {
        Ok(text) => text,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(ProcessError(format!("{STAND_IN}: {err}"))),
    };
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            stand_in_line(line)
                .ok_or_else(|| ProcessError(format!("{STAND_IN} has the line \"{line}\"")))
        })
        .collect()
}

fn stand_in_line(line: &str) -> Option<(Process, bool)> {
    let fields: Vec<&str> = line.split('|').collect();
    let (id, parent, program, bytes, stays) = match fields.as_slice() {
        [id, parent, program, bytes] => (id, parent, program, bytes, false),
        [id, parent, program, bytes, "stays"] => (id, parent, program, bytes, true),
        _ => return None,
    };
    let process = Process {
        id: id.parse().ok()?,
        parent: Some(parent.parse().ok()?),
        program: PathBuf::from(program),
        bytes: bytes.parse().ok()?,
        started: 0,
    };
    Some((process, stays))
}
