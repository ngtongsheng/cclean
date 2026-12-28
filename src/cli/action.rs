use std::path::PathBuf;
use std::time::SystemTime;

use cclean::{Approval, Consent, Item, plan_hash, preview_models, save_plan};
use clap::Args;

use super::CliError;
use super::session::Session;
use super::style::Paint;
use super::{apply, output, prompt, report, selection};

#[derive(Debug, Default, Args)]
pub struct CleanArgs {
    /// Targets from cclean list (default: everything that is free)
    #[arg(value_name = "TARGET")]
    pub targets: Vec<String>,

    /// A model file for ai-models, from cclean check ai-models (repeatable)
    #[arg(long, value_name = "PATH")]
    pub item: Vec<PathBuf>,

    /// Model to point launchers at when a deleted model is named in them
    #[arg(long, value_name = "PATH")]
    pub repoint_to: Option<PathBuf>,
}

/// `clean`, and `run` when no target is named.
pub fn run(args: &CleanArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let made = SystemTime::now();
    let selection = selection::items(args, &session, made, json)?;

    let said_yes = prompt::can_ask(json);
    if said_yes {
        if selection.items.is_empty() {
            return output::line("Nothing to clean.");
        }
        let preview = preview_models(
            &session.roots,
            &session.protected,
            &selection.items,
            selection.repoint_to.as_deref(),
        )
        .map_err(|err| CliError::Usage(err.to_string()))?;
        let text = report::preview(&selection.items, preview.as_ref(), paths, Paint::stderr());
        if !prompt::confirm(&text)? {
            return output::line("Nothing was changed.");
        }
    } else {
        refuse_asks(args, &selection.items)?;
    }
    let plan = save_plan(&session.state, selection.items, selection.repoint_to, made)?;
    // The plan holds the items that were shown, whatever is in its file by now.
    let consent = if said_yes {
        Consent::Person(plan_hash(&plan)?)
    } else {
        Consent::FreeOnly
    };
    apply::execute(&session, &plan.plan, consent, json, paths)
}

/// Without a person nothing at all is done when one item needs a yes.
fn refuse_asks(args: &CleanArgs, items: &[Item]) -> Result<(), CliError> {
    let asks = items
        .iter()
        .filter(|item| item.approval != Approval::Free)
        .count();
    if asks == 0 {
        return Ok(());
    }
    let mut command = format!("cclean clean {}", args.targets.join(" "));
    for path in &args.item {
        command.push_str(&format!(" --item \"{}\"", path.display()));
    }
    if let Some(path) = &args.repoint_to {
        command.push_str(&format!(" --repoint-to \"{}\"", path.display()));
    }
    Err(CliError::NeedsYes(format!(
        "{asks} of these items need a person to say yes; run `{command}` in a terminal without --json"
    )))
}
