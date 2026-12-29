//! `memory`: which programs use the memory. `memory close` asks the named ones to close, always after
//! a yes.

use std::path::Path;
use std::time::SystemTime;

use cclean::{
    AppMemory, Item, ItemResult, MEMORY, MemoryList, ProcessError, RunItem, WSL, WhyNot,
    list_memory, memory_item,
};
use clap::{Args, Subcommand};

use super::CliError;
use super::action;
use super::output::{self, human_bytes};
use super::selection::Selection;
use super::session::Session;
use super::style::Paint;
use super::wrap::one_line;

/// How many programs the text shows.
const SHOWN: usize = 15;

#[derive(Debug, Args)]
pub struct MemoryArgs {
    #[command(subcommand)]
    pub action: Option<MemoryAction>,
}

#[derive(Debug, Subcommand)]
pub enum MemoryAction {
    /// Ask the named programs to close, never by force; this always needs a yes
    Close(CloseArgs),
}

#[derive(Debug, Args)]
pub struct CloseArgs {
    /// The whole name of a program, or its id from cclean memory --paths
    #[arg(value_name = "APP", required = true)]
    pub apps: Vec<String>,
}

pub fn run(args: &MemoryArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let Some(action) = &args.action else {
        let list = list_memory(&session.roots, &session.place).map_err(unreadable)?;
        if json {
            return output::json(&list);
        }
        return output::line(text(&list, paths, Paint::stdout()).trim_end());
    };
    let made = SystemTime::now();
    let selection = selection(action, &session)?;
    action::carry_out(&session, selection, made, json, paths)
}

fn unreadable(err: ProcessError) -> CliError {
    CliError::Failed(err.to_string())
}

/// The items that close the named programs, each once.
pub fn selection(action: &MemoryAction, session: &Session) -> Result<Selection, CliError> {
    let MemoryAction::Close(CloseArgs { apps: names }) = action;
    let apps = list_memory(&session.roots, &session.place)
        .map_err(unreadable)?
        .apps;
    let mut items: Vec<Item> = Vec::new();
    for name in names {
        let app = find(name, &apps)?;
        if let Some(why) = app.why_not {
            let why = why_not(why);
            let text = format!("\"{name}\" {why}, so cclean does not close it");
            return Err(CliError::Usage(one_line(&text)));
        }
        let item = memory_item(app);
        if !items.contains(&item) {
            items.push(item);
        }
    }
    Ok(Selection {
        items,
        repoint_to: None,
    })
}

/// Why a program is never closed, after its name.
pub fn why_not(why: WhyNot) -> &'static str {
    match why {
        WhyNot::AiModel => "runs an AI model",
        WhyNot::Caller => "started this command, or it is a terminal or an agent",
    }
}

/// What is not in the list.
pub fn not_listed(list: &MemoryList) -> String {
    format!(
        "Not listed: Windows and programs whose file is unknown, {}.",
        human_bytes(list.windows_bytes)
    )
}

/// The one program with this id or this whole name, in any case.
fn find<'a>(wanted: &str, apps: &'a [AppMemory]) -> Result<&'a AppMemory, CliError> {
    let lower = wanted.trim().to_lowercase();
    let by = |text: fn(&AppMemory) -> &str| -> Vec<&'a AppMemory> {
        let same = |app: &&AppMemory| text(app).to_lowercase() == lower;
        apps.iter().filter(same).collect()
    };
    let mut found = by(|app| &app.id);
    if found.is_empty() {
        found = by(|app| &app.name);
    }
    match found.as_slice() {
        [app] => Ok(app),
        [] => Err(CliError::Usage(one_line(&format!(
            "no running program has the whole name or the id \"{wanted}\"; `cclean memory --json` \
             lists names and ids, without the parts of Windows, which cclean never closes"
        )))),
        several => {
            let ids: Vec<String> = several.iter().map(|a| format!("\"{}\"", a.id)).collect();
            Err(CliError::Usage(one_line(&format!(
                "{} programs have the name \"{wanted}\"; use an id: {}",
                ids.len(),
                ids.join(", ")
            ))))
        }
    }
}

/// The biggest programs, and how much the others and Windows use.
fn text(list: &MemoryList, paths: bool, paint: Paint) -> String {
    let used = list.total_bytes.saturating_sub(list.available_bytes);
    let heading = format!(
        "Memory  {} of {} in use",
        human_bytes(used),
        human_bytes(list.total_bytes)
    );
    let mut text = format!("{}\n", paint.heading(&heading));
    for app in list.apps.iter().take(SHOWN) {
        let count = match app.processes {
            1 => String::new(),
            count => format!(", {count} processes"),
        };
        let why = match app.why_not {
            None => "",
            Some(WhyNot::AiModel) => " (runs an AI model, never closed)",
            Some(WhyNot::Caller) => " (terminal or agent, never closed)",
        };
        let (size, name) = (human_bytes(app.bytes), one_line(&app.name));
        text.push_str(&format!("  {size:>9}  {name}{count}{why}\n"));
        if paths {
            text.push_str(&format!("             {}\n", one_line(&app.id)));
        }
    }
    match list.apps.len().saturating_sub(SHOWN) {
        0 => {}
        1 => text.push_str("  and 1 more program\n"),
        more => text.push_str(&format!("  and {more} more programs\n")),
    }
    text.push_str(&format!("\n{}\n", not_listed(list)));
    text
}

/// A program that would be closed, in the words of cclean, whatever the plan file says. Empty for an
/// item of another kind.
pub fn block(item: &Item) -> String {
    if item.target != MEMORY {
        return String::new();
    }
    let changes = if item.path == Path::new(WSL) {
        "Docker and all Linux programs stop, and work in them that is not saved is lost."
    } else {
        "It gets the same message as from the X of its window. With work that is not saved it can \
         ask you first. cclean does not start it again."
    };
    format!(
        "Close: {}\n  Memory: {}\n  What changes: {changes}\n",
        one_line(&item.path.to_string_lossy()),
        human_bytes(item.bytes)
    )
}

/// What became of a program.
pub fn result(item: &RunItem, paint: Paint) -> String {
    let name = one_line(&item.path.to_string_lossy());
    let error = one_line(item.error.as_deref().unwrap_or("no reason given"));
    let freed = item.freed_memory_bytes.map(human_bytes);
    let line = match item.result {
        ItemResult::Skipped => format!("Left: {name}: {error}"),
        ItemResult::Failed => {
            let part = freed.map_or_else(String::new, |freed| {
                format!(" A part of it closed, which freed {freed} of memory.")
            });
            paint.bad(&format!("Failed: {name}: {error}{part}"))
        }
        ItemResult::Done => match freed {
            Some(freed) => format!("Closed: {name}, {freed} of memory"),
            None => format!("Closed: {name}"),
        },
    };
    format!("{line}\n")
}
