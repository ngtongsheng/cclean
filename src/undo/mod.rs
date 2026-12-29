//! What of a run can be put back now. It only reads; `apply` does the plan that is made of it.

mod settings;

use std::fmt;

use serde::Serialize;

use crate::apps::is_autostart_entry;
use crate::debloat::{SettingsRegistry, setting, store_app};
use crate::history::{ItemResult, Run, RunItem, RunState, read_run};
use crate::state::{StateError, StateFolder};
use crate::target::{ADMIN_TEST, APPS, Item, LEFTOVERS};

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
        /// What it put back.
        settings: Vec<&'static str>,
    },
    /// It only deleted files or removed programs.
    OnlyDeleted {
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
            Self::IsUndo { run, settings } if settings.is_empty() => {
                write!(f, "run {run} is itself an undo, and it changed nothing")
            }
            Self::IsUndo { run, settings } => write!(
                f,
                "run {run} is itself an undo; `cclean debloat {}` turns off again what it put back",
                settings.join(" ")
            ),
            Self::OnlyDeleted { run } => write!(
                f,
                "run {run} only deleted files or removed programs; deleted files and removed \
                 programs cannot come back"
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
    registry: &SettingsRegistry,
    run: &str,
) -> Result<Undo, UndoError> {
    let id = run.to_owned();
    let run = read_run(state, run)?;
    if run.state == RunState::Running {
        return Err(UndoError::GoingOn { run: id });
    }
    if run.undo_of.is_some() {
        let settings = run
            .changed_settings
            .iter()
            .filter_map(|changed| setting(&changed.target).map(|setting| setting.id))
            .collect();
        return Err(UndoError::IsUndo { run: id, settings });
    }
    let mut left = Vec::new();
    let items = settings::undo_items(&run.changed_settings, registry, &mut left);
    for item in run.items.iter().filter(|item| is_gone(item)) {
        let why = if item.target == APPS {
            "A removed program cannot come back."
        } else if store_app(&item.target).is_some() {
            "cclean cannot put back a Store app."
        } else if item.target == LEFTOVERS && is_autostart_entry(&item.path) {
            "cclean cannot put back an autostart entry."
        } else {
            "Deleted files cannot come back."
        };
        note(&mut left, &item.target, why.to_owned());
    }
    if !items.is_empty() {
        return Ok(Undo { items, left });
    }
    Err(if only_deleted(&run) {
        UndoError::OnlyDeleted { run: id }
    } else {
        UndoError::NothingLeft { run: id, left }
    })
}

/// Whether the run deleted or removed what this entry is about.
fn is_gone(item: &RunItem) -> bool {
    let is_done = item.result == ItemResult::Done && item.target != ADMIN_TEST;
    setting(&item.target).is_none() && (is_done || item.freed_bytes > 0)
}

fn only_deleted(run: &Run) -> bool {
    run.changed_settings.is_empty()
        && run.removed_autostart.is_empty()
        && run.removed_store_apps.is_empty()
        && run.items.iter().any(is_gone)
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
