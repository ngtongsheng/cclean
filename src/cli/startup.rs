//! `startup`: what starts at sign-in. `startup off` and `startup on` switch the named entries, always
//! after a yes.

use std::time::SystemTime;

use cclean::{
    Item, ItemResult, Run, RunItem, StartupEntry, StartupState, list_startup, startup_item,
};
use clap::{Args, Subcommand};

use super::CliError;
use super::selection::Selection;
use super::session::Session;
use super::style::Paint;
use super::wrap::one_line;
use super::{action, output, report};

#[derive(Debug, Args)]
pub struct StartupArgs {
    #[command(subcommand)]
    pub action: Option<StartupAction>,
}

#[derive(Debug, Subcommand)]
pub enum StartupAction {
    /// Turn the named entries off, so that they do not start at sign-in; this always needs a yes
    Off(NamesArgs),
    /// Turn the named entries on again; this always needs a yes
    On(NamesArgs),
}

#[derive(Debug, Args)]
pub struct NamesArgs {
    /// The whole name of an entry, or its id from cclean startup --paths
    #[arg(value_name = "NAME", required = true)]
    pub names: Vec<String>,
}

impl StartupAction {
    fn wanted(&self) -> (StartupState, &[String]) {
        match self {
            Self::Off(args) => (StartupState::Off, &args.names),
            Self::On(args) => (StartupState::On, &args.names),
        }
    }
}

pub fn run(args: &StartupArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let Some(action) = &args.action else {
        let list = list_startup(&session.roots);
        if json {
            return output::json(&list);
        }
        return output::line(report::startup(&list, paths, Paint::stdout()).trim_end());
    };
    let made = SystemTime::now();
    let selection = selection(action, &session)?;
    if selection.items.is_empty() && !json {
        return output::line(&nothing_to_switch(action));
    }
    action::carry_out(&session, selection, made, json, paths)
}

/// The items that switch the named entries, each once and without those that are as wanted.
pub fn selection(action: &StartupAction, session: &Session) -> Result<Selection, CliError> {
    let (to, names) = action.wanted();
    let entries = list_startup(&session.roots).entries;
    let mut items: Vec<Item> = Vec::new();
    for name in names {
        let entry = find(name, &entries)?;
        if !entry.changeable {
            return Err(CliError::Usage(format!(
                "\"{name}\" is set by a policy of this PC, so cclean cannot switch it"
            )));
        }
        if entry.state == to {
            continue;
        }
        if entry.admin {
            return Err(CliError::Usage(format!(
                "\"{name}\" starts for everyone on this PC, and cclean cannot switch such entries \
                 yet"
            )));
        }
        let item = startup_item(entry, to);
        if !items.contains(&item) {
            items.push(item);
        }
    }
    Ok(Selection {
        items,
        repoint_to: None,
    })
}

/// The one entry with this id or this whole name, in any case.
fn find<'a>(wanted: &str, entries: &'a [StartupEntry]) -> Result<&'a StartupEntry, CliError> {
    let lower = wanted.trim().to_lowercase();
    let by = |text: fn(&StartupEntry) -> &str| -> Vec<&'a StartupEntry> {
        let same = |entry: &&StartupEntry| text(entry).to_lowercase() == lower;
        entries.iter().filter(same).collect()
    };
    let mut found = by(|entry| &entry.id);
    if found.is_empty() {
        found = by(|entry| &entry.name);
    }
    match found.as_slice() {
        [entry] => Ok(entry),
        [] => Err(CliError::Usage(format!(
            "nothing that starts at sign-in has the whole name or the id \"{wanted}\"; `cclean \
             startup --paths` lists names and ids"
        ))),
        several => {
            let ids: Vec<String> = several.iter().map(|e| format!("\"{}\"", e.id)).collect();
            let text = format!(
                "{} entries have the name \"{wanted}\"; use an id: {}",
                ids.len(),
                ids.join(", ")
            );
            Err(CliError::Usage(one_line(&text)))
        }
    }
}

/// The text when every named entry is as wanted.
pub fn nothing_to_switch(action: &StartupAction) -> String {
    let (word, names) = match action {
        StartupAction::Off(args) => ("Off", &args.names),
        StartupAction::On(args) => ("On", &args.names),
    };
    format!("{word} already: {}. Nothing was changed.", names.join(", "))
}

/// What the question about `items`, all of them startup entries, is about.
pub fn asks_to(items: &[Item]) -> &'static str {
    let all = |state| {
        let to = |item: &Item| item.startup.as_ref().map(|startup| startup.to);
        items.iter().all(|item| to(item) == Some(state))
    };
    if all(StartupState::Off) {
        "turn this off"
    } else if all(StartupState::On) {
        "turn this on"
    } else {
        "do this"
    }
}

/// An entry that would be switched, in the words of cclean, whatever the plan file says. `undo_of`
/// is the run that the switch reverts.
pub fn block(item: &Item, undo_of: Option<&str>) -> String {
    let name = one_line(&item.path.to_string_lossy());
    let Some(startup) = &item.startup else {
        return format!("{name}\n  The plan does not say how to switch it.\n");
    };
    let (word, change) = match startup.to {
        StartupState::Off => ("Turn off", "It does not start at sign-in any more."),
        StartupState::On => ("Turn on", "It starts at sign-in again."),
    };
    let word = match undo_of {
        Some(_) => "Put back",
        None => word,
    };
    let before = undo_of.map_or_else(String::new, |run| {
        format!(" So it was before run {}.", one_line(run))
    });
    format!(
        "{word}: {name}\n  Entry: {}\n  What changes: {change}{before}\n  Why it asks: It changes \
         what starts when you sign in.\n",
        one_line(&startup.id)
    )
}

/// What became of an entry.
pub fn result(run: &Run, item: &RunItem, paint: Paint) -> String {
    let name = one_line(&item.path.to_string_lossy());
    let error = one_line(item.error.as_deref().unwrap_or("no reason given"));
    let line = match item.result {
        ItemResult::Skipped => format!("Left: {name}: {error}"),
        ItemResult::Failed => paint.bad(&format!("Failed: {name}: {error}")),
        ItemResult::Done if run.undo_of.is_some() => format!("Put back: {name}"),
        ItemResult::Done => {
            let turned_on = run.changed_startup.iter().any(|changed| {
                item.path.as_os_str() == changed.name.as_str() && changed.to == StartupState::On
            });
            let word = if turned_on { "on" } else { "off" };
            format!("Turned {word}: {name}")
        }
    };
    format!("{line}\n")
}
