//! The programs that a plan asks to close. Each is looked up again: only what still runs and may be
//! closed now gets the close message.

use crate::approve::Place;
use crate::history::{ItemResult, Run, RunItem};
use crate::memory::{Process, WSL, WhyNot, close, running};
use crate::models::paths_match;
use crate::roots::Roots;
use crate::state::StateError;
use crate::target::Item;

/// Closes the programs. `save` gets the run after each one. Returns whether something was closed.
pub(crate) fn apply_memory(
    roots: &Roots,
    place: &Place,
    items: &[Item],
    run: &mut Run,
    mut save: impl FnMut(&Run) -> Result<(), StateError>,
) -> Result<bool, StateError> {
    let mut closed_something = false;
    for planned in items {
        let entry = close_planned(roots, place, planned);
        closed_something |= entry.freed_memory_bytes.is_some();
        run.items.push(entry);
        save(run)?;
    }
    Ok(closed_something)
}

fn close_planned(roots: &Roots, place: &Place, planned: &Item) -> RunItem {
    let untouched = |result, why: &str| run_item(planned, result, None, Some(why.to_owned()));
    if *place == Place::MovedState {
        let why = "CCLEAN_HOME is set, so nothing is closed here.";
        return untouched(ItemResult::Failed, why);
    }
    let running = match running(roots, place) {
        Ok(running) => running,
        Err(err) => return untouched(ItemResult::Failed, &err.to_string()),
    };
    let is_it = |process: &Process| paths_match(&process.program, &planned.path);
    if running.windows.iter().any(is_it) {
        let why = "It is a part of Windows, or its file is unknown, so cclean never closes it.";
        return untouched(ItemResult::Failed, why);
    }
    let program = running
        .programs
        .iter()
        .find(|program| paths_match(program.app.id.as_ref(), &planned.path));
    let Some(program) = program else {
        return untouched(ItemResult::Skipped, "It does not run any more.");
    };
    match program.app.why_not {
        Some(WhyNot::AiModel) => {
            return untouched(
                ItemResult::Failed,
                "It runs an AI model now, so cclean does not close it.",
            );
        }
        Some(WhyNot::Caller) => {
            return untouched(
                ItemResult::Failed,
                "It started cclean, or it is a terminal or an agent, so cclean never closes it.",
            );
        }
        None => {}
    }
    let left = match close(&program.processes, place) {
        Ok(left) => left,
        Err(why) => return untouched(ItemResult::Failed, &why),
    };
    let has_ended = |process: &&Process| !left.iter().any(|left| left.is_same(process));
    let ended: Vec<&Process> = program.processes.iter().filter(has_ended).collect();
    let freed = (!ended.is_empty()).then(|| ended.iter().map(|process| process.bytes).sum());
    if left.is_empty() {
        return run_item(planned, ItemResult::Done, freed, None);
    }
    let why = if program.app.id == WSL {
        "It still runs after 60 seconds."
    } else {
        "It still runs. It may ask you something, or it went to the tray."
    };
    run_item(planned, ItemResult::Failed, freed, Some(why.to_owned()))
}

fn run_item(
    planned: &Item,
    result: ItemResult,
    freed_memory_bytes: Option<u64>,
    error: Option<String>,
) -> RunItem {
    RunItem {
        target: planned.target.clone(),
        path: planned.path.clone(),
        result,
        freed_bytes: 0,
        freed_memory_bytes,
        recycled_bytes: None,
        error,
    }
}
