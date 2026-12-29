//! What of a run can be put back now, and for Store apps and autostart entries how. `find_undo`
//! only reads; `apply` does the plan that is made of it.

mod autostart;
mod settings;
mod startup;
mod store_apps;

use std::fmt;
use std::path::Path;

use serde::Serialize;

pub(crate) use self::autostart::restore_entries;
pub(crate) use self::store_apps::install_store_apps;
use crate::approve::Place;
use crate::apps::is_autostart_entry;
use crate::debloat::{Packages, setting, store_app};
use crate::history::{ItemResult, Run, RunItem, RunState, read_run};
use crate::roots::Roots;
use crate::startup::StartupState;
use crate::state::{StateError, StateFolder};
use crate::target::{
    ADMIN_TEST, APPS, COMPONENT_CLEANUP, EXPLORE, Item, LEFTOVERS, MEMORY, SYSTEM_FILES, TRIM,
    is_optimise, is_startup,
};

/// What an undo of one run would do.
#[derive(Debug)]
pub struct Undo {
    /// Never empty.
    pub items: Vec<Item>,
    pub left: Vec<NotPutBack>,
}

/// Something that the run changed and that stays as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotPutBack {
    pub target: String,
    /// A sentence for a person.
    pub why: String,
}

#[derive(Debug)]
pub enum UndoError {
    State(StateError),
    GoingOn {
        run: String,
    },
    IsUndo {
        run: String,
        /// What changes again what it put back: each a command and what it does.
        again: Vec<String>,
        changed_something: bool,
    },
    /// It only deleted files or removed programs.
    OnlyDeleted {
        run: String,
    },
    /// It ran repairs of Windows.
    Repaired {
        run: String,
    },
    /// It only emptied caches, as `optimise` does.
    OnlyEmptied {
        run: String,
    },
    NothingLeft {
        run: String,
        left: Vec<NotPutBack>,
    },
}

impl fmt::Display for UndoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::State(err) => err.fmt(f),
            Self::GoingOn { run } => {
                write!(f, "run {run} is still going on; undo it when it has ended")
            }
            Self::IsUndo {
                run,
                again,
                changed_something: false,
            } if again.is_empty() => {
                write!(f, "run {run} is itself an undo, and it changed nothing")
            }
            Self::IsUndo { run, again, .. } if again.is_empty() => {
                write!(f, "run {run} is itself an undo, which cannot be undone")
            }
            Self::IsUndo { run, again, .. } => {
                write!(f, "run {run} is itself an undo; {}", again.join("; "))
            }
            Self::OnlyDeleted { run } => write!(
                f,
                "run {run} only deleted files or removed programs; deleted files and removed \
                 programs cannot come back"
            ),
            Self::Repaired { run } => write!(
                f,
                "run {run} ran repairs of Windows, which cannot be undone; there is nothing to put back"
            ),
            Self::OnlyEmptied { run } => write!(
                f,
                "run {run} only emptied caches that Windows fills again by itself; there is nothing \
                 to put back"
            ),
            Self::NothingLeft { run, left } => {
                write!(f, "run {run} has nothing left to put back")?;
                left.iter()
                    .try_for_each(|left| write!(f, "; {}: {}", left.target, left.why))
            }
        }
    }
}

impl std::error::Error for UndoError {}

impl From<StateError> for UndoError {
    fn from(err: StateError) -> Self {
        Self::State(err)
    }
}

/// Reads the run with this id and looks what of it can be put back. A run that was cut off counts:
/// it can have changed something.
pub fn find_undo(
    state: &StateFolder,
    roots: &Roots,
    place: &Place,
    run: &str,
) -> Result<Undo, UndoError> {
    let id = run.to_owned();
    let run = read_run(state, run)?;
    if run.state == RunState::Running {
        return Err(UndoError::GoingOn { run: id });
    }
    if run.undo_of.is_some() {
        let again = commands_to_change_again(&run);
        let changed_something = run.items.iter().any(|item| item.result == ItemResult::Done);
        return Err(UndoError::IsUndo {
            run: id,
            again,
            changed_something,
        });
    }
    let mut left = Vec::new();
    let mut items = settings::undo_items(&run.changed_settings, &roots.settings(), &mut left);
    let packages = Packages::at(place);
    items.extend(store_apps::undo_items(
        &run.removed_store_apps,
        &packages,
        &mut left,
    ));
    items.extend(autostart::undo_items(
        &run.removed_autostart,
        roots,
        &mut left,
    ));
    items.extend(startup::undo_items(&run.changed_startup, roots, &mut left));
    // Store apps and autostart entries have records of their own, seen to above.
    let has_record = |item: &RunItem| {
        store_app(&item.target).is_some()
            || (item.target == LEFTOVERS && is_autostart_entry(&item.path))
    };
    for item in run.items.iter().filter(|item| is_gone(item)) {
        let why = if item.target == APPS {
            "A removed program cannot come back."
        } else if item.target == MEMORY {
            "cclean does not start a closed program again; its owner does."
        } else if item.target == EXPLORE {
            "The files are in the Recycle Bin; Windows restores them there."
        } else if has_record(item) {
            continue;
        } else {
            "Deleted files cannot come back."
        };
        note(&mut left, &item.target, why.to_owned());
    }
    if !items.is_empty() {
        return Ok(Undo { items, left });
    }
    Err(if repaired(&run) {
        UndoError::Repaired { run: id }
    } else if only_emptied(&run) {
        UndoError::OnlyEmptied { run: id }
    } else if only_deleted(&run) {
        UndoError::OnlyDeleted { run: id }
    } else {
        UndoError::NothingLeft { run: id, left }
    })
}

/// How to change again what an undo run put back.
fn commands_to_change_again(run: &Run) -> Vec<String> {
    let mut again = Vec::new();
    let debloat = put_back_by(run);
    if !debloat.is_empty() {
        let ids = debloat.join(" ");
        again.push(format!(
            "`cclean debloat {ids}` turns off again what it put back"
        ));
    }
    for state in [StartupState::Off, StartupState::On] {
        let ids: Vec<String> = run
            .changed_startup
            .iter()
            .filter(|changed| changed.from == state)
            // One without an entry is of a run that was cut off, which may not have written it.
            .filter(|changed| {
                let is_it = |item: &RunItem| {
                    item.target == changed.target && item.path == Path::new(&changed.name)
                };
                run.items.iter().any(is_it)
            })
            .map(|changed| format!("\"{}\"", changed.id))
            .collect();
        if !ids.is_empty() {
            let (word, ids) = (state.word(), ids.join(" "));
            again.push(format!(
                "`cclean startup {word} {ids}` turns {word} again what it put back"
            ));
        }
    }
    again
}

/// The settings and Store apps that an undo run put back, also a setting that it put back in part.
/// A record without an entry is of a run that was cut off, which may not have written it.
fn put_back_by(run: &Run) -> Vec<&'static str> {
    let has_record = |target: &str| run.changed_settings.iter().any(|c| c.target == target);
    let settings = run
        .items
        .iter()
        .filter(|item| item.result == ItemResult::Done || has_record(&item.target))
        .filter_map(|item| setting(&item.target).map(|setting| setting.id));
    let installed = run
        .items
        .iter()
        .filter(|item| item.result == ItemResult::Done)
        .filter_map(|item| store_app(&item.target).map(|app| app.id));
    settings.chain(installed).collect()
}

/// Whether the run deleted, removed or closed what this entry is about.
fn is_gone(item: &RunItem) -> bool {
    let is_done = item.result == ItemResult::Done && item.target != ADMIN_TEST;
    // A setting, a startup entry and what a repair works on are changed, not deleted.
    let is_changed = setting(&item.target).is_some()
        || is_startup(&item.target)
        || [SYSTEM_FILES, TRIM].contains(&item.target.as_str());
    !is_changed && (is_done || item.freed_bytes > 0 || item.freed_memory_bytes.is_some())
}

fn only_deleted(run: &Run) -> bool {
    run.changed_settings.is_empty()
        && run.removed_autostart.is_empty()
        && run.removed_store_apps.is_empty()
        && run.changed_startup.is_empty()
        && run
            .items
            .iter()
            .any(|item| is_gone(item) && ![EXPLORE, MEMORY].contains(&item.target.as_str()))
}

/// Whether an optimise run did at least one repair.
fn repaired(run: &Run) -> bool {
    let repairs = [COMPONENT_CLEANUP, SYSTEM_FILES, TRIM];
    run.items.iter().all(|item| is_optimise(&item.target))
        && run
            .items
            .iter()
            .any(|item| item.result == ItemResult::Done && repairs.contains(&item.target.as_str()))
}

/// Whether all that is gone is what Windows makes again.
fn only_emptied(run: &Run) -> bool {
    let mut gone = run.items.iter().filter(|item| is_gone(item)).peekable();
    gone.peek().is_some()
        && gone.all(|item| is_optimise(&item.target) && item.target != COMPONENT_CLEANUP)
}

/// The same reason once for each target.
fn note(left: &mut Vec<NotPutBack>, target: &str, why: String) {
    let entry = NotPutBack {
        target: target.to_owned(),
        why,
    };
    if !left.contains(&entry) {
        left.push(entry);
    }
}
