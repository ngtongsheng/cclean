use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::apply_apps::apply_apps;
use crate::apply_autostart::apply_autostart;
use crate::apply_debloat::{
    apply_debloat, changed_by_copy, drop_unchanged_records, prepare_admin_items, remove_store_apps,
};
use crate::apply_explore::apply_explore;
use crate::apply_memory::apply_memory;
use crate::apply_models::apply_models;
use crate::apply_optimise::apply_optimise;
use crate::apply_startup::{apply_startup, drop_unchanged_startup, prepare_startup_of_pc};
use crate::approve::Place;
use crate::apps::is_autostart_entry;
use crate::clean::{
    Deletion, Left, LeftReason, ProtectedPaths, delete_target, inspect_unused, lies_in,
    program_using, running_programs,
};
use crate::debloat::{Packages, setting, store_app};
use crate::elevate::run_admin_items;
use crate::history::{
    ItemResult, Run, RunItem, RunState, close_interrupted, read_run, running_run, save_run,
};
use crate::models::{ACTIVE_ERROR, active_model_paths};
use crate::plan::{Plan, PlanHash, mark_used, plan_hash, read_plan};
use crate::recycle_bin::{self, RecycleBin};
use crate::roots::Roots;
use crate::scan::find_items;
use crate::state::{RUNS, StateError, StateFolder, unix_ms};
use crate::target::{
    AI_MODELS, APPS, Approval, EXPLORE, Item, LEFTOVERS, MEMORY, STARTUP, Source, Target, approval,
    is_optimise, is_startup, needs_admin, source, targets, tool_cache,
};
use crate::undo::{install_store_apps, restore_entries};

/// Who agreed to the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consent {
    /// Nobody was asked, so a plan with an ask item is refused.
    FreeOnly,
    /// A person saw the plan with this hash and said yes to it.
    Person(PlanHash),
}

/// Where `apply` works.
#[derive(Debug, Clone, Copy)]
pub struct Workplace<'a> {
    pub roots: &'a Roots,
    pub protected: &'a ProtectedPaths,
    /// Decides whether Windows may be asked for admin rights.
    pub place: &'a Place,
    /// The full path of cclean, for its copy with admin rights.
    pub program: &'a Path,
}

#[derive(Debug)]
pub enum ApplyError {
    State(StateError),
    /// Another cclean is changing something. The run is unknown while that one is starting.
    Busy {
        run: Option<String>,
    },
    AlreadyUsed {
        plan: String,
        run: String,
    },
    TooOld {
        plan: String,
    },
    /// A person said no to it.
    Declined {
        plan: String,
    },
    /// The saved plan is not the one that the person saw.
    NotAsShown {
        plan: String,
    },
    /// It undoes a run, but it has an item that is no setting.
    NotAnUndo {
        plan: String,
    },
    NeedsYes {
        plan: String,
        items: Vec<Item>,
    },
}

impl fmt::Display for ApplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::State(err) => err.fmt(f),
            Self::Busy { run: Some(run) } => {
                write!(
                    f,
                    "run {run} is still going on; try again when it has ended"
                )
            }
            Self::Busy { run: None } => {
                write!(
                    f,
                    "another cclean is starting a run; try again when it has ended"
                )
            }
            Self::AlreadyUsed { plan, run } => write!(
                f,
                "plan {plan} was already used by run {run}; make a new plan"
            ),
            Self::TooOld { plan } => write!(
                f,
                "plan {plan} was not made in the last 24 hours; make a new plan"
            ),
            Self::Declined { plan } => {
                write!(f, "a person said no to plan {plan}; make a new plan")
            }
            Self::NotAsShown { plan } => write!(
                f,
                "plan {plan} was changed after it was shown; make a new plan"
            ),
            Self::NotAnUndo { plan } => write!(
                f,
                "plan {plan} is an undo, but it has something else than settings, Store apps, \
                 autostart entries and startup entries; make a new plan"
            ),
            Self::NeedsYes { plan, items } => write!(
                f,
                "plan {plan} needs a person to say yes to {} of its items",
                items.len()
            ),
        }
    }
}

impl std::error::Error for ApplyError {}

impl From<StateError> for ApplyError {
    fn from(err: StateError) -> Self {
        Self::State(err)
    }
}

/// Does what a saved plan says, once. Each item is looked for again, and only what still
/// qualifies and did not change since the plan was made is deleted. An error means that
/// nothing was changed, except when saving the run itself fails on the way.
///
/// `on_saved` gets the run each time it was saved: before the first change, after each item
/// and at the end.
pub fn apply(
    state: &StateFolder,
    workplace: Workplace<'_>,
    plan_id: &str,
    consent: Consent,
    now: SystemTime,
    mut on_saved: impl FnMut(&Run),
) -> Result<Run, ApplyError> {
    let Workplace {
        roots,
        protected,
        place,
        program,
    } = workplace;
    let Some(_lock) = state.lock_for_change()? else {
        return Err(ApplyError::Busy {
            run: running_run(state)?,
        });
    };
    let mut plan = read_plan(state, plan_id)?;
    let made = check_usable(&plan, consent, now)?;
    close_interrupted(state)?;
    // What an undo puts back lies in the run that it undoes.
    let undone = match &plan.undo_of {
        Some(run) => Some(read_run(state, run)?),
        None => None,
    };

    let mut run = state.create(&RUNS, |run| Run {
        run,
        plan: plan.plan.clone(),
        undo_of: plan.undo_of.clone(),
        state: RunState::Running,
        started_at_ms: unix_ms(now),
        ended_at_ms: None,
        freed_bytes: 0,
        items: Vec::new(),
        launcher_updates: Vec::new(),
        apps: Vec::new(),
        removed_autostart: Vec::new(),
        changed_settings: Vec::new(),
        removed_store_apps: Vec::new(),
        changed_startup: Vec::new(),
    })?;
    mark_used(state, &mut plan, &run.run)?;
    on_saved(&run);

    let mut deleted_something = false;
    // These seven first, so that what is no file, and what goes to the Recycle Bin, never gets to
    // the code that scans and deletes for good.
    let (startup, others): (Vec<Item>, Vec<Item>) = plan
        .items
        .iter()
        .cloned()
        .partition(|item| item.target == STARTUP);
    let (memory, others): (Vec<Item>, Vec<Item>) =
        others.into_iter().partition(|item| item.target == MEMORY);
    let (explore, others): (Vec<Item>, Vec<Item>) =
        others.into_iter().partition(|item| item.target == EXPLORE);
    let (optimise, others): (Vec<Item>, Vec<Item>) = others
        .into_iter()
        // The repairs go to the copy with admin rights.
        .partition(|item| is_optimise(&item.target) && !needs_admin(&item.target));
    let (admin, others): (Vec<Item>, Vec<Item>) = others
        .into_iter()
        .partition(|item| needs_admin(&item.target));
    let (settings, others): (Vec<Item>, Vec<Item>) = others
        .into_iter()
        .partition(|item| setting(&item.target).is_some());
    let (store_apps, others): (Vec<Item>, Vec<Item>) = others
        .into_iter()
        .partition(|item| store_app(&item.target).is_some());
    let (apps, others): (Vec<Item>, Vec<Item>) =
        others.into_iter().partition(|item| item.target == APPS);
    let (models, folders): (Vec<Item>, Vec<Item>) = others
        .into_iter()
        .partition(|item| item.target == AI_MODELS);
    let (autostart, folders): (Vec<Item>, Vec<Item>) = folders
        .into_iter()
        .partition(|item| item.target == LEFTOVERS && is_autostart_entry(&item.path));
    if !models.is_empty() {
        // The whole plan, so that no launcher is pointed into a folder that goes next.
        let outcome = apply_models(
            roots,
            protected,
            &plan.items,
            plan.repoint_to.as_deref(),
            made,
        );
        deleted_something |= outcome.deleted_something;
        run.freed_bytes += outcome.entries.iter().map(|e| e.freed_bytes).sum::<u64>();
        run.items.extend(outcome.entries);
        run.launcher_updates = outcome.launcher_updates;
        save_run(state, &run)?;
        on_saved(&run);
    }

    let ids: Vec<&str> = folders.iter().map(|item| item.target.as_str()).collect();
    let current = find_items(roots, &ids, now, |_| {}).items;
    let changes = Changes {
        roots,
        protected,
        place,
        own_state: own_state(state, &current)?,
        current,
        made,
        now,
    };
    for planned in &folders {
        let outcome = changes.apply_item(planned);
        deleted_something |= outcome.deleted_something;
        run.freed_bytes += outcome.entries.iter().map(|e| e.freed_bytes).sum::<u64>();
        run.items.extend(outcome.entries);
        save_run(state, &run)?;
        on_saved(&run);
    }

    if !autostart.is_empty() {
        let save = |run: &Run| {
            save_run(state, run)?;
            on_saved(run);
            Ok(())
        };
        deleted_something |= match &undone {
            Some(undone) => restore_entries(roots, undone, &autostart, &mut run, save)?,
            None => apply_autostart(roots, &autostart, &mut run, save)?,
        };
    }

    if !startup.is_empty() {
        deleted_something |= apply_startup(roots, &startup, &mut run, |run| {
            save_run(state, run)?;
            on_saved(run);
            Ok(())
        })?;
    }

    if !optimise.is_empty() {
        deleted_something |= apply_optimise(roots, place, protected, &optimise, &mut run, |run| {
            save_run(state, run)?;
            on_saved(run);
            Ok(())
        })?;
    }

    if !memory.is_empty() {
        deleted_something |= apply_memory(roots, place, &memory, &mut run, |run| {
            save_run(state, run)?;
            on_saved(run);
            Ok(())
        })?;
    }

    if !explore.is_empty() {
        deleted_something |= apply_explore(workplace, &explore, made, &mut run, |run| {
            save_run(state, run)?;
            on_saved(run);
            Ok(())
        })?;
    }

    if !settings.is_empty() {
        deleted_something |= apply_debloat(&roots.settings(), &settings, &mut run, |run| {
            save_run(state, run)?;
            on_saved(run);
            Ok(())
        })?;
    }

    if !store_apps.is_empty() {
        let packages = Packages::at(place);
        let save = |run: &Run| {
            save_run(state, run)?;
            on_saved(run);
            Ok(())
        };
        deleted_something |= match &undone {
            Some(undone) => {
                install_store_apps(roots, &packages, undone, &store_apps, &mut run, save)?
            }
            None => remove_store_apps(&packages, &store_apps, &mut run, save)?,
        };
    }

    if !apps.is_empty() {
        deleted_something |= apply_apps(workplace, &apps, &mut run, |run| {
            save_run(state, run)?;
            on_saved(run);
            Ok(())
        })?;
    }

    // Last and in one call, so that Windows asks once. What they do is compiled into cclean, so
    // nothing here goes through the code that deletes planned paths.
    let settings = roots.settings();
    let admin = prepare_admin_items(&settings, admin, &mut run, |run| {
        save_run(state, run)?;
        on_saved(run);
        Ok(())
    })?;
    let admin = prepare_startup_of_pc(roots, admin, &mut run, |run| {
        save_run(state, run)?;
        on_saved(run);
        Ok(())
    })?;
    if !admin.is_empty() {
        let entries = run_admin_items(place, program, plan_hash(&plan)?, &admin);
        // A job can fail after it deleted or changed a part.
        deleted_something |= entries
            .iter()
            .any(|e| e.result == ItemResult::Done || e.freed_bytes > 0)
            || changed_by_copy(&settings, &admin);
        run.freed_bytes += entries.iter().map(|e| e.freed_bytes).sum::<u64>();
        drop_unchanged_records(&settings, &admin, &entries, &mut run);
        deleted_something |= drop_unchanged_startup(roots, &mut run);
        run.items.extend(entries);
        save_run(state, &run)?;
        on_saved(&run);
    }

    let failed = run.items.iter().any(|i| i.result == ItemResult::Failed);
    run.state = match (failed, deleted_something) {
        (false, _) => RunState::Done,
        (true, true) => RunState::Partial,
        (true, false) => RunState::Failed,
    };
    run.ended_at_ms = Some(unix_ms(SystemTime::now()));
    save_run(state, &run)?;
    on_saved(&run);
    Ok(run)
}

/// Whether `apply` would take this plan, without changing anything. Returns the time it was
/// made.
pub fn check_usable(
    plan: &Plan,
    consent: Consent,
    now: SystemTime,
) -> Result<SystemTime, ApplyError> {
    if let Some(run) = &plan.used_by {
        return Err(ApplyError::AlreadyUsed {
            plan: plan.plan.clone(),
            run: run.clone(),
        });
    }
    if plan.declined {
        return Err(ApplyError::Declined {
            plan: plan.plan.clone(),
        });
    }
    if let Consent::Person(shown) = consent
        && plan_hash(plan)? != shown
    {
        return Err(ApplyError::NotAsShown {
            plan: plan.plan.clone(),
        });
    }
    // The file can be edited, and an undo must never delete anything.
    if plan.undo_of.is_some() && plan.items.iter().any(|item| !can_be_undo(item)) {
        return Err(ApplyError::NotAnUndo {
            plan: plan.plan.clone(),
        });
    }
    let made = plan
        .made_at()
        .filter(|_| plan.is_valid_at(now))
        .ok_or_else(|| ApplyError::TooOld {
            plan: plan.plan.clone(),
        })?;
    if consent == Consent::FreeOnly {
        let asks: Vec<Item> = plan
            .items
            .iter()
            .filter(|item| needs_yes(item))
            .cloned()
            .collect();
        if !asks.is_empty() {
            return Err(ApplyError::NeedsYes {
                plan: plan.plan.clone(),
                items: asks,
            });
        }
    }
    Ok(made)
}

/// Whether an undo can have this item: one of the kinds that it puts back.
fn can_be_undo(item: &Item) -> bool {
    setting(&item.target).is_some()
        || store_app(&item.target).is_some()
        || is_startup(&item.target)
        || (item.target == LEFTOVERS && is_autostart_entry(&item.path))
}

/// Whether a person has to say yes before this item is done. The plan file can be edited, and
/// admin rights, apps, what they left behind, the extras of Windows, what starts at sign-in,
/// closing a program and what a person named to delete are never free.
pub fn needs_yes(item: &Item) -> bool {
    item.approval != Approval::Free
        || [APPS, EXPLORE, LEFTOVERS, MEMORY].contains(&item.target.as_str())
        || needs_admin(&item.target)
        || setting(&item.target).is_some()
        || store_app(&item.target).is_some()
        || is_startup(&item.target)
}

/// The state folder, also in the spelling it has when it is reached through an item:
/// `CCLEAN_HOME` may lie in Temp and be written with a short name.
fn own_state(state: &StateFolder, items: &[Item]) -> Result<Vec<PathBuf>, StateError> {
    let real_state = fs::canonicalize(state.path()).map_err(|error| StateError::Io {
        path: state.path().to_path_buf(),
        error,
    })?;
    let mut paths = vec![state.path().to_path_buf()];
    for item in items {
        // An item that cannot be resolved is gone or refused later.
        if let Ok(real_item) = fs::canonicalize(&item.path)
            && let Ok(inside) = real_state.strip_prefix(&real_item)
        {
            paths.push(item.path.join(inside));
        }
    }
    Ok(paths)
}

struct Changes<'a> {
    roots: &'a Roots,
    protected: &'a ProtectedPaths,
    /// Decides which running programs count.
    place: &'a Place,
    own_state: Vec<PathBuf>,
    /// What a scan finds now for the targets of the plan.
    current: Vec<Item>,
    made: SystemTime,
    now: SystemTime,
}

struct Outcome {
    entries: Vec<RunItem>,
    deleted_something: bool,
}

impl Changes<'_> {
    fn apply_item(&self, planned: &Item) -> Outcome {
        let target = targets().find(|target| target.id == planned.target);
        let source = target.and_then(|target| source(target, self.roots));
        // The item of the Recycle Bin is a name, not a path.
        if !matches!(source, Some(Source::RecycleBin { .. }))
            && self.protected.protects(&planned.path)
        {
            return untouched(planned, ItemResult::Failed, "protected path");
        }
        let current = self
            .current
            .iter()
            .find(|item| item.target == planned.target && item.path == planned.path);
        let (Some(current), Some(target)) = (current, target) else {
            return untouched(
                planned,
                ItemResult::Skipped,
                "It is gone, or it is not something this target may clean.",
            );
        };
        if let Some(reason) = no_longer_free(planned, &current.approval) {
            return untouched(planned, ItemResult::Skipped, reason);
        }
        let is_free = current.approval == Approval::Free;

        if let Some(Source::RecycleBin { bin }) = &source {
            return empty_bin(planned, bin, self.made);
        }

        // Half of a build folder is of no use, so it goes as a whole or not at all.
        if let Some(Source::Nested { .. }) = source {
            if self
                .own_state
                .iter()
                .any(|own| own.starts_with(&planned.path))
            {
                return untouched(
                    planned,
                    ItemResult::Skipped,
                    "cclean keeps its own plans and runs in it.",
                );
            }
            match inspect_unused(&planned.path, self.made, self.protected) {
                Ok(newest) => {
                    let approval = approval(target, newest, self.now);
                    if let Some(reason) = no_longer_free(planned, &approval) {
                        return untouched(planned, ItemResult::Skipped, reason);
                    }
                }
                Err(left) => {
                    let error = format!("{}: {}", left.path.display(), left.message);
                    return untouched(planned, result_of(&left, is_free), error);
                }
            }
        }
        self.delete(target, planned, is_free)
    }

    fn delete(&self, target: &Target, planned: &Item, is_free: bool) -> Outcome {
        let own_state = ProtectedPaths::new(self.own_state.clone());
        // These hold models, or can hold one, so what a process uses is looked up right before.
        let active = if matches!(target.id, "huggingface" | "torch" | LEFTOVERS) {
            match active_model_paths(self.roots) {
                Ok(paths) => paths,
                Err(err) => {
                    let reason = format!("It can hold a model that is in use, and {err}.");
                    return untouched(planned, ItemResult::Failed, reason);
                }
            }
        } else {
            Vec::new()
        };
        // Half of what an app left is of no use to the program that has the model loaded.
        if target.id == LEFTOVERS && active.iter().any(|path| lies_in(&planned.path)(path)) {
            return untouched(planned, ItemResult::Failed, ACTIVE_ERROR);
        }
        let tools = match tool_cache(target) {
            Some(cache) => Some(cache.programs),
            None if target.id == LEFTOVERS => Some([].as_slice()),
            None => None,
        };
        if let Some(tools) = tools {
            let running = match running_programs(self.place) {
                Ok(running) => running,
                Err(err) => {
                    let reason = format!("A running program can need it, and {err}.");
                    return untouched(planned, ItemResult::Failed, reason);
                }
            };
            if let Some(program) = program_using(&running, tools, &planned.path) {
                let reason = format!(
                    "{} is running and can need it. Try again when it has ended.",
                    program.display()
                );
                return untouched(planned, ItemResult::Skipped, reason);
            }
        }
        let protected = self.protected.with(&active);
        let mut deletion = Deletion::of_plan(&protected, &own_state, self.made);
        delete_target(
            target,
            self.roots,
            std::slice::from_ref(&planned.path),
            &mut deletion,
        );

        let mut whole = RunItem {
            target: planned.target.clone(),
            path: planned.path.clone(),
            result: ItemResult::Done,
            freed_bytes: deletion.freed_bytes,
            freed_memory_bytes: None,
            recycled_bytes: None,
            error: None,
        };
        let mut files = Vec::new();
        let active = ProtectedPaths::new(active);
        for mut left in deletion.left {
            if active.protects(&left.path) {
                ACTIVE_ERROR.clone_into(&mut left.message);
            }
            let result = result_of(&left, is_free);
            if left.path == planned.path {
                whole.result = result;
                whole.error = Some(left.message);
                continue;
            }
            files.push(RunItem {
                target: planned.target.clone(),
                path: left.path,
                result,
                freed_bytes: 0,
                freed_memory_bytes: None,
                recycled_bytes: None,
                error: Some(left.message),
            });
        }
        if whole.error.is_none() && !deletion.deleted_something && !files.is_empty() {
            let failed = files.iter().any(|file| file.result == ItemResult::Failed);
            whole.result = if failed {
                ItemResult::Failed
            } else {
                ItemResult::Skipped
            };
            whole.error = Some("Nothing in it could be deleted.".to_owned());
        }
        files.insert(0, whole);
        Outcome {
            entries: files,
            deleted_something: deletion.deleted_something,
        }
    }
}

/// Empties the bin of what was in it when the plan was made.
fn empty_bin(planned: &Item, bin: &RecycleBin, made: SystemTime) -> Outcome {
    let emptied = match recycle_bin::empty(bin, made) {
        Ok(emptied) => emptied,
        Err(err) => {
            let reason = format!("The Recycle Bin could not be read: {err}");
            return untouched(planned, ItemResult::Failed, reason);
        }
    };
    if emptied.taken == 0 {
        let reason = "Everything in it was put in after the plan was made.";
        return untouched(planned, ItemResult::Skipped, reason);
    }
    let (result, error) = if emptied.left == 0 {
        (ItemResult::Done, None)
    } else {
        let mut error = format!("Entries still in the Recycle Bin: {}.", emptied.left);
        if let Some(cause) = emptied.error {
            error = format!("{error} {cause}");
        }
        (ItemResult::Failed, Some(error))
    };
    Outcome {
        entries: vec![RunItem {
            target: planned.target.clone(),
            path: planned.path.clone(),
            result,
            freed_bytes: emptied.freed_bytes,
            freed_memory_bytes: None,
            recycled_bytes: None,
            error,
        }],
        deleted_something: emptied.left < emptied.taken || emptied.freed_bytes > 0,
    }
}

fn no_longer_free(planned: &Item, current: &Approval) -> Option<String> {
    match (&planned.approval, current) {
        (Approval::Free, Approval::Ask { reason }) => {
            Some(format!("It is no longer free to clean. {reason}"))
        }
        _ => None,
    }
}

/// Files in use are normal in a cache and no reason to call a run failed.
fn result_of(left: &Left, is_free: bool) -> ItemResult {
    match left.reason {
        LeftReason::Changed | LeftReason::StillNeeded => ItemResult::Skipped,
        LeftReason::InUse if is_free => ItemResult::Skipped,
        LeftReason::InUse | LeftReason::Refused => ItemResult::Failed,
    }
}

fn untouched(planned: &Item, result: ItemResult, error: impl Into<String>) -> Outcome {
    Outcome {
        entries: vec![RunItem {
            target: planned.target.clone(),
            path: planned.path.clone(),
            result,
            freed_bytes: 0,
            freed_memory_bytes: None,
            recycled_bytes: None,
            error: Some(error.into()),
        }],
        deleted_something: false,
    }
}
