//! Which programs run now, for caches that a tool must not lose while it works.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use sysinfo::{ProcessRefreshKind, RefreshKind, System, UpdateKind};

use super::protect::lies_in;
use crate::approve::Place;
use crate::models::{ProcessError, model_programs};

/// The running programs of a test home, one full path or name per line.
const STAND_IN: &str = "stand-ins/running.txt";
/// The same for programs that run with an AI model, and for the files of these models.
const MODELS_STAND_IN: &str = "stand-ins/running-models.txt";

/// The program files that run now. One whose path Windows does not tell is only a name.
pub(crate) fn running_programs(place: &Place) -> Result<Vec<PathBuf>, ProcessError> {
    match place {
        Place::TestHome(home) => programs_from_file(&home.join(STAND_IN)),
        // A moved state folder does not move the caches, so the real programs count.
        Place::Pc | Place::MovedState => programs_of_this_pc(),
    }
}

/// The programs that run with an AI model, and these models.
pub(crate) fn running_models(place: &Place) -> Result<Vec<PathBuf>, ProcessError> {
    match place {
        Place::TestHome(home) => programs_from_file(&home.join(MODELS_STAND_IN)),
        Place::Pc | Place::MovedState => model_programs(),
    }
}

fn programs_from_file(path: &Path) -> Result<Vec<PathBuf>, ProcessError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(PathBuf::from)
            .collect()),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(err) => Err(ProcessError(format!("{}: {err}", path.display()))),
    }
}

fn programs_of_this_pc() -> Result<Vec<PathBuf>, ProcessError> {
    let system = System::new_with_specifics(
        RefreshKind::nothing()
            .with_processes(ProcessRefreshKind::nothing().with_exe(UpdateKind::Always)),
    )
    .map_err(|err| ProcessError(err.to_string()))?;
    // This process runs, so an empty list was not read.
    if system.processes().is_empty() {
        return Err(ProcessError("it is empty".to_owned()));
    }
    Ok(system
        .processes()
        .values()
        .map(|process| {
            process
                .exe()
                .filter(|path| !path.as_os_str().is_empty())
                .map_or_else(|| PathBuf::from(process.name()), Path::to_path_buf)
        })
        .collect())
}

/// The first of the `running` programs that is one of `tools` or lies in `folder`.
pub(crate) fn program_using<'a>(
    running: &'a [PathBuf],
    tools: &[&str],
    folder: &Path,
) -> Option<&'a Path> {
    let lies_inside = lies_in(folder);
    let is_tool = |program: &Path| {
        program
            .file_stem()
            .is_some_and(|name| tools.iter().any(|tool| name.eq_ignore_ascii_case(tool)))
    };
    running
        .iter()
        .map(PathBuf::as_path)
        .find(|program| is_tool(program) || lies_inside(program))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_program_is_in_the_real_list() {
        let program = std::env::current_exe().unwrap();
        let running = running_programs(&Place::MovedState).unwrap();

        assert!(program_using(&running, &[], program.parent().unwrap()).is_some());
        let name = program.file_stem().unwrap().to_str().unwrap();
        assert!(program_using(&running, &[name], Path::new("elsewhere")).is_some());
    }

    #[test]
    fn a_name_alone_lies_in_no_folder() {
        let here = std::env::current_dir().unwrap();
        let running = [PathBuf::from("python.exe")];

        assert_eq!(program_using(&running, &["uv"], &here), None);
    }
}
