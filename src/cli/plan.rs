use std::time::SystemTime;

use cclean::save_plan;
use clap::{Args, Subcommand};

use super::CliError;
use super::action::CleanArgs;
use super::session::Session;
use super::{output, report, selection};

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
}

pub fn run(args: &PlanArgs, json: bool) -> Result<(), CliError> {
    let names: &[String] = match &args.action {
        PlanAction::Run => &[],
        PlanAction::Clean(clean) => &clean.targets,
    };
    let session = Session::from_env()?;
    let made = SystemTime::now();
    let items = selection::items(names, &session.roots, made)?;
    let plan = save_plan(&session.state, items, made)?;
    if json {
        return output::json(&plan);
    }
    output::line(&format!(
        "{}Plan {} is saved and nothing was changed. `cclean apply {}` does it.",
        report::items(&plan.items),
        plan.plan,
        plan.plan
    ))
}
