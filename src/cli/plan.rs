use std::time::SystemTime;

use cclean::{Plan, preview_models, save_plan};
use clap::{Args, Subcommand};

use super::CliError;
use super::action::CleanArgs;
use super::apps::{self, AppsAction};
use super::explore::{self, ExploreAction};
use super::memory::{self, MemoryAction};
use super::optimise::{self, OptimiseArgs};
use super::session::Session;
use super::startup::{self, StartupAction};
use super::style::Paint;
use super::undo::{self, UndoArgs};
use super::{debloat, output, report, selection};

#[derive(Debug, Args)]
pub struct PlanArgs {
    #[command(subcommand)]
    pub action: PlanAction,
}

#[derive(Debug, Subcommand)]
pub enum PlanAction {
    /// All free cleaning
    Run,
    /// The named targets, or all that is free
    Clean(CleanArgs),
    /// The named installed apps
    Apps(PlanAppsArgs),
    /// The named Windows extras
    Debloat(PlanDebloatArgs),
    /// Turning the named startup entries off or on
    Startup(PlanStartupArgs),
    /// Closing the named programs
    Memory(PlanMemoryArgs),
    /// Moving the named files and folders to the Recycle Bin
    Explore(PlanExploreArgs),
    /// The named optimise items, or all that is free
    Optimise(OptimiseArgs),
    /// Putting back the settings that a run changed
    Undo(UndoArgs),
}

#[derive(Debug, Args)]
pub struct PlanAppsArgs {
    #[command(subcommand)]
    pub action: AppsAction,
}

#[derive(Debug, Args)]
pub struct PlanDebloatArgs {
    /// Settings and Store apps from cclean debloat
    #[arg(value_name = "ID", required = true)]
    pub ids: Vec<String>,
}

#[derive(Debug, Args)]
pub struct PlanStartupArgs {
    #[command(subcommand)]
    pub action: StartupAction,
}

#[derive(Debug, Args)]
pub struct PlanMemoryArgs {
    #[command(subcommand)]
    pub action: MemoryAction,
}

#[derive(Debug, Args)]
pub struct PlanExploreArgs {
    #[command(subcommand)]
    pub action: ExploreAction,
}

pub fn run(args: &PlanArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let made = SystemTime::now();
    let selection = match &args.action {
        PlanAction::Run => selection::items(&CleanArgs::default(), &session, made, json)?,
        PlanAction::Clean(clean) => selection::items(clean, &session, made, json)?,
        PlanAction::Apps(PlanAppsArgs {
            action: AppsAction::Remove(remove),
        }) => apps::selection(&remove.apps, &session)?,
        PlanAction::Debloat(PlanDebloatArgs { ids }) => {
            let selection = debloat::selection(ids, &session)?;
            if selection.items.is_empty() && !json {
                return output::line(&debloat::off_already(ids));
            }
            selection
        }
        PlanAction::Startup(PlanStartupArgs { action }) => {
            let selection = startup::selection(action, &session)?;
            if selection.items.is_empty() && !json {
                return output::line(&startup::nothing_to_switch(action));
            }
            selection
        }
        PlanAction::Memory(PlanMemoryArgs { action }) => memory::selection(action, &session)?,
        PlanAction::Explore(PlanExploreArgs { action }) => explore::selection(action, &session)?,
        PlanAction::Optimise(args) => optimise::selection(&args.ids, &session)?,
        PlanAction::Undo(args) => return undo::save(args, &session, made, json, paths),
    };
    let preview = preview_models(
        &session.roots,
        &session.protected,
        &selection.items,
        selection.repoint_to.as_deref(),
    )
    .map_err(|err| CliError::Usage(err.to_string()))?;
    let plan = save_plan(&session.state, selection.items, selection.repoint_to, made)?;
    if json {
        return output::json(&plan);
    }
    output::line(&format!(
        "{}{}",
        report::preview(&plan.items, None, preview.as_ref(), paths, Paint::stdout()),
        is_saved(&plan)
    ))
}

pub fn is_saved(plan: &Plan) -> String {
    format!(
        "Plan {0} is saved and nothing was changed. `cclean apply {0}` does it.",
        plan.plan
    )
}
