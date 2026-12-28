use std::time::SystemTime;

use cclean::{Approval, Consent, Item, save_plan};
use clap::Args;

use super::CliError;
use super::session::Session;
use super::{apply, output, prompt, report, selection};

#[derive(Debug, Args)]
pub struct CleanArgs {
    /// Targets from cclean list (default: everything that is free)
    #[arg(value_name = "TARGET")]
    pub targets: Vec<String>,
}

/// `clean`, and `run` when no target is named.
pub fn run(names: &[String], json: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let made = SystemTime::now();
    let items = selection::items(names, &session.roots, made)?;

    let consent = if prompt::can_ask(json) {
        if items.is_empty() {
            return output::line("Nothing to clean.");
        }
        if !prompt::confirm(&report::items(&items))? {
            return output::line("Nothing was changed.");
        }
        Consent::Person
    } else {
        refuse_asks(names, &items)?;
        Consent::FreeOnly
    };
    let plan = save_plan(&session.state, items, made)?;
    apply::execute(&session, &plan.plan, consent, json)
}

/// Without a person nothing at all is done when one item needs a yes.
fn refuse_asks(names: &[String], items: &[Item]) -> Result<(), CliError> {
    let asks = items
        .iter()
        .filter(|item| item.approval != Approval::Free)
        .count();
    if asks == 0 {
        return Ok(());
    }
    let command = format!("cclean clean {}", names.join(" "));
    Err(CliError::NeedsYes(format!(
        "{asks} of these items need a person to say yes; run `{command}` in a terminal without --json"
    )))
}
