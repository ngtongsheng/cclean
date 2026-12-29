//! Which programs use the memory, and which of them cclean may ask to close.

mod close;
mod processes;

use std::path::{Path, PathBuf};

use serde::Serialize;

pub(crate) use self::close::close;
pub(crate) use self::processes::{Process, memory_of_this_pc};
use self::processes::{own_process, processes, wsl_bytes};
use crate::approve::Place;
use crate::clean::{lies_in, running_models};
use crate::models::{ProcessError, paths_match};
use crate::roots::Roots;

/// The id and the name of WSL, which has no program file.
pub const WSL: &str = "WSL";

/// Terminals and agents. The one that runs cclean is among the parents too, but the yes window has
/// other parents. A name also stands for its variants, such as `wezterm-gui`.
const NEVER_CLOSED: [&str; 14] = [
    "windowsterminal",
    "wt",
    "conhost",
    "openconsole",
    "wezterm",
    "alacritty",
    "herdr",
    "cmd",
    "powershell",
    "pwsh",
    "bash",
    "claude",
    "codex",
    "opencode",
];
const MODEL_SERVERS: [&str; 3] = ["basalt", "llama-server", "ollama"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MemoryList {
    pub total_bytes: u64,
    pub available_bytes: u64,
    /// Biggest first.
    pub apps: Vec<AppMemory>,
    /// What the programs of Windows use, and those whose file is unknown.
    pub windows_bytes: u64,
}

/// All processes of one program file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppMemory {
    /// The full path of the program, or `WSL`.
    pub id: String,
    /// The file name without `.exe`.
    pub name: String,
    pub processes: usize,
    /// The sum of the working sets.
    pub bytes: u64,
    pub can_close: bool,
    pub why_not: Option<WhyNot>,
}

/// Why cclean never closes a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyNot {
    /// It runs an AI model.
    AiModel,
    /// It started this cclean, or it is a terminal or an agent.
    Caller,
}

/// What runs now.
#[derive(Debug, Default)]
pub(crate) struct Running {
    pub programs: Vec<Program>,
    /// Never closed: parts of Windows, and what has no known path.
    pub windows: Vec<Process>,
}

#[derive(Debug)]
pub(crate) struct Program {
    pub app: AppMemory,
    pub processes: Vec<Process>,
}

/// The memory by program. With a moved state folder no program is listed.
pub fn list_memory(roots: &Roots, place: &Place) -> Result<MemoryList, ProcessError> {
    let (total_bytes, available_bytes) = memory_of_this_pc()?;
    let running = running(roots, place)?;
    Ok(MemoryList {
        total_bytes,
        available_bytes,
        windows_bytes: running.windows.iter().map(|process| process.bytes).sum(),
        apps: running.programs.into_iter().map(|p| p.app).collect(),
    })
}

pub(crate) fn running(roots: &Roots, place: &Place) -> Result<Running, ProcessError> {
    if *place == Place::MovedState {
        return Ok(Running::default());
    }
    let all = processes(place)?;
    // After the processes, so that each of them that runs a model is in it.
    let models = running_models(place)?;
    let windows = roots
        .windows
        .as_deref()
        .ok_or_else(|| ProcessError("the folder of Windows is unknown".to_owned()))?;
    let is_of_windows = lies_in(windows);
    let parents = parents(own_process(place, &all), &all);

    let mut groups: Vec<(PathBuf, Vec<Process>)> = Vec::new();
    for mut process in all {
        let id = if process.is_wsl() {
            process.bytes = wsl_bytes(&process, place);
            PathBuf::from(WSL)
        } else {
            process.program.clone()
        };
        match groups.iter_mut().find(|(known, _)| paths_match(known, &id)) {
            Some((_, processes)) => processes.push(process),
            None => groups.push((id, vec![process])),
        }
    }

    let mut running = Running::default();
    for (id, processes) in groups {
        let is_wsl = processes.iter().all(Process::is_wsl);
        if !is_wsl && (!id.is_absolute() || is_of_windows(&id)) {
            running.windows.extend(processes);
            continue;
        }
        let name = program_name(&id);
        let is_parent = processes
            .iter()
            .any(|process| parents.contains(&process.id));
        let why_not =
            if is_parent || is_one_of(&name, &NEVER_CLOSED) || is_one_of(&name, &["cclean"]) {
                Some(WhyNot::Caller)
            } else if is_one_of(&name, &MODEL_SERVERS) || models.iter().any(|m| paths_match(m, &id))
            {
                Some(WhyNot::AiModel)
            } else {
                None
            };
        running.programs.push(Program {
            app: AppMemory {
                id: id.to_string_lossy().into_owned(),
                name,
                processes: processes.len(),
                bytes: processes.iter().map(|process| process.bytes).sum(),
                can_close: why_not.is_none(),
                why_not,
            },
            processes,
        });
    }
    running
        .programs
        .sort_by(|a, b| (b.app.bytes, &a.app.id).cmp(&(a.app.bytes, &b.app.id)));
    Ok(running)
}

/// The ids of the processes above `own`.
fn parents(own: Option<&Process>, all: &[Process]) -> Vec<u32> {
    let mut parents = Vec::new();
    let mut child = own;
    while let Some(process) = child {
        child = all.iter().find(|candidate| {
            Some(candidate.id) == process.parent
                // One that started later only got the id of a parent that has ended.
                && (process.started == 0 || candidate.started <= process.started)
                && !parents.contains(&candidate.id)
        });
        parents.extend(child.map(|parent| parent.id));
    }
    parents
}

fn program_name(path: &Path) -> String {
    let is_exe = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("exe"));
    let name = if is_exe {
        path.file_stem()
    } else {
        path.file_name()
    };
    name.unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Whether `name` is one of `known`, alone or with more after a sign: `basalt-073`.
fn is_one_of(name: &str, known: &[&str]) -> bool {
    let name = name.to_lowercase();
    known.iter().any(|known| {
        name.strip_prefix(known)
            .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(id: u32, parent: u32, started: u64) -> Process {
        Process {
            id,
            parent: Some(parent),
            program: PathBuf::from("x"),
            bytes: 1,
            started,
        }
    }

    #[test]
    fn a_known_name_also_stands_for_its_variants() {
        for name in ["Basalt", "basalt-073", "ollama app", "llama-server"] {
            assert!(is_one_of(name, &MODEL_SERVERS), "{name}");
        }
        for name in ["basalts", "my-ollama", "llama"] {
            assert!(!is_one_of(name, &MODEL_SERVERS), "{name}");
        }
    }

    #[test]
    fn a_reused_id_is_no_parent() {
        let all = [
            process(1, 0, 10),
            process(2, 1, 20),
            process(3, 2, 30),
            process(4, 3, 40),
        ];
        assert_eq!(parents(Some(&all[3]), &all), [3, 2, 1]);

        let reused = [process(1, 0, 10), process(2, 1, 50), process(3, 2, 30)];
        assert!(parents(Some(&reused[2]), &reused).is_empty());

        let circle = [process(1, 2, 10), process(2, 1, 10)];
        assert_eq!(parents(Some(&circle[0]), &circle), [2, 1]);
    }
}
