//! `explore [folder]`: what is in a folder, or with `--files` the biggest files at any depth,
//! the biggest first. `explore delete` moves named files and folders to the Recycle Bin, always
//! after a yes.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cclean::{
    EXPLORE, EntryKind, FolderEntry, FolderSizes, FoundFile, Item, ItemResult, Refusals, RunItem,
    StartError, find_files, list_folder, start_folder,
};
use clap::{Args, Subcommand};
use serde::Serialize;

use super::CliError;
use super::action;
use super::output::{self, human_bytes};
use super::selection::Selection;
use super::session::Session;
use super::style::Paint;
use super::wrap::one_line;

const DEFAULT_LIMIT: usize = 50;
pub(crate) const DEFAULT_MIN_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Debug, Args)]
#[command(args_conflicts_with_subcommands = true)]
pub struct ExploreArgs {
    #[command(subcommand)]
    pub action: Option<ExploreAction>,

    /// The folder to list (default: %USERPROFILE%)
    pub folder: Option<PathBuf>,

    /// List the biggest files at any depth
    #[arg(long)]
    pub files: bool,

    /// With --files, the smallest size to list: bytes, or an integer with K, M or G (default: 100M)
    #[arg(long = "min-size", value_parser = cclean::parse_size)]
    pub min_size: Option<u64>,

    /// Maximum entries to show (0 = no limit)
    #[arg(long, default_value_t = DEFAULT_LIMIT)]
    pub limit: usize,
}

#[derive(Debug, Subcommand)]
pub enum ExploreAction {
    /// Move the named files and folders to the Recycle Bin; this always needs a yes
    Delete(DeleteArgs),
}

#[derive(Debug, Args)]
pub struct DeleteArgs {
    /// Files and folders, without wildcards
    #[arg(value_name = "PATH", required = true)]
    pub paths: Vec<PathBuf>,
}

/// One thing in a list, and why `explore delete` does not take it, as far as its path tells.
#[derive(Serialize)]
struct Listed<'a, T> {
    #[serde(flatten)]
    found: &'a T,
    why_not: Option<String>,
}

#[derive(Serialize)]
struct FolderDoc<'a> {
    folder: &'a str,
    bytes: u64,
    total_entries: usize,
    skipped_dirs: u64,
    entries: Vec<Listed<'a, FolderEntry>>,
}

#[derive(Serialize)]
struct FilesDoc<'a> {
    folder: &'a str,
    min_bytes: u64,
    total_matches: usize,
    skipped_dirs: u64,
    files: Vec<Listed<'a, FoundFile>>,
}

pub fn run(args: &ExploreArgs, json: bool, paths: bool) -> Result<(), CliError> {
    if args.min_size.is_some() && !args.files {
        return Err(CliError::Usage("--min-size needs --files".to_owned()));
    }
    let session = Session::from_env()?;
    if let Some(action) = &args.action {
        let made = SystemTime::now();
        let selection = selection(action, &session)?;
        return action::carry_out(&session, selection, made, json, paths);
    }
    // The text does not show the reasons, and the installed apps have to be read for them.
    let refusals = json.then(|| refusals(&session));
    let named = args
        .folder
        .as_deref()
        .unwrap_or(&session.roots.user_profile);
    let folder = start_folder(named).map_err(refused)?;
    if args.files {
        return run_files(&folder, args, refusals.as_ref());
    }
    let sizes = FolderSizes::read(&folder);
    let entries = list_folder(&folder, &sizes).map_err(|err| unreadable(&folder, &err))?;
    let shown = shown(args.limit, entries.len());
    let name = folder.to_string_lossy();
    let doc = FolderDoc {
        folder: &name,
        bytes: entries.iter().map(|entry| entry.bytes).sum(),
        total_entries: entries.len(),
        skipped_dirs: sizes.skipped_dirs(),
        entries: listed(&entries[..shown], refusals.as_ref(), |entry| &entry.path),
    };
    if json {
        return output::json(&doc);
    }
    output::line(text(&doc, paths, Paint::stdout()).trim_end())
}

/// The items that move the named files and folders.
pub fn selection(action: &ExploreAction, session: &Session) -> Result<Selection, CliError> {
    let ExploreAction::Delete(DeleteArgs { paths }) = action;
    let items = refusals(session)
        .items(paths)
        .map_err(|reason| CliError::Usage(one_line(&reason)))?;
    Ok(Selection {
        items,
        repoint_to: None,
    })
}

pub(crate) fn refusals(session: &Session) -> Refusals<'_> {
    Refusals::read(&session.roots, &session.protected, &session.program)
}

fn listed<'a, T>(
    found: &'a [T],
    refusals: Option<&Refusals<'_>>,
    path: impl Fn(&T) -> &Path,
) -> Vec<Listed<'a, T>> {
    found
        .iter()
        .map(|found| Listed {
            found,
            why_not: refusals.and_then(|refusals| refusals.why_not(path(found))),
        })
        .collect()
}

fn shown(limit: usize, total: usize) -> usize {
    match limit {
        0 => total,
        limit => limit.min(total),
    }
}

/// With `refusals` it gives JSON, which has the reasons in it.
fn run_files(
    folder: &Path,
    args: &ExploreArgs,
    refusals: Option<&Refusals<'_>>,
) -> Result<(), CliError> {
    // The walk only counts a start that cannot be listed, which would read as no files.
    std::fs::read_dir(folder).map_err(|err| unreadable(folder, &err))?;
    let min_bytes = args.min_size.unwrap_or(DEFAULT_MIN_BYTES);
    let found = find_files(folder, min_bytes);
    let name = folder.to_string_lossy();
    let doc = FilesDoc {
        folder: &name,
        min_bytes,
        total_matches: found.files.len(),
        skipped_dirs: found.skipped_dirs,
        files: listed(
            &found.files[..shown(args.limit, found.files.len())],
            refusals,
            |file| &file.path,
        ),
    };
    if refusals.is_some() {
        return output::json(&doc);
    }
    output::line(files_text(&doc).trim_end())
}

fn files_text(doc: &FilesDoc) -> String {
    let min = human_bytes(doc.min_bytes);
    let mut text = match doc.total_matches {
        0 => format!("No files at or above {min}.\n"),
        total => {
            let noun = if total == 1 { "match" } else { "matches" };
            let mut heading = format!("Files at or above {min}: {total} {noun}");
            if doc.files.len() != total {
                heading.push_str(&format!(" (showing {})", doc.files.len()));
            }
            heading + "\n"
        }
    };
    for file in doc.files.iter().map(|listed| listed.found) {
        let size = human_bytes(file.bytes);
        let path = one_line(&file.path.to_string_lossy());
        text.push_str(&format!("{size:>10}  {path}\n"));
    }
    text.push_str(&unread(doc.skipped_dirs));
    text
}

pub(crate) fn unread(skipped_dirs: u64) -> String {
    match skipped_dirs {
        0 => String::new(),
        1 => "\n1 folder could not be read.\n".to_owned(),
        count => format!("\n{count} folders could not be read.\n"),
    }
}

pub(crate) fn refused(err: StartError) -> CliError {
    let quoted = |path: &Path| format!("\"{}\"", path.display());
    let message = match err {
        StartError::Missing(path) => format!("there is no folder {}", quoted(&path)),
        StartError::File(path) => format!("{} is a file, not a folder", quoted(&path)),
        StartError::Link {
            link,
            real: Some(real),
        } => format!(
            "{} is a link, which cclean does not follow; explore {}",
            quoted(&link),
            quoted(&real)
        ),
        StartError::Link { link, real: None } => {
            format!("{} is a link that leads nowhere", quoted(&link))
        }
        StartError::Unreadable(path, err) => return unreadable(&path, &err),
    };
    CliError::Usage(one_line(&message))
}

pub(crate) fn unreadable(folder: &Path, err: &std::io::Error) -> CliError {
    let message = format!("could not read \"{}\": {err}", folder.display());
    CliError::Failed(one_line(&message))
}

fn text(doc: &FolderDoc, paths: bool, paint: Paint) -> String {
    let heading = format!(
        "Folder  {}  {}",
        one_line(doc.folder),
        human_bytes(doc.bytes)
    );
    let mut text = format!("{}\n", paint.heading(&heading));
    for entry in doc.entries.iter().map(|listed| listed.found) {
        let (size, name) = (human_bytes(entry.bytes), entry_name(entry, paths));
        text.push_str(&format!("  {size:>9}  {name}\n"));
    }
    match doc.total_entries - doc.entries.len() {
        0 => {}
        1 => text.push_str("  and 1 more entry\n"),
        more => text.push_str(&format!("  and {more} more entries\n")),
    }
    text.push_str(&unread(doc.skipped_dirs));
    text
}

/// The name of an entry on one line, or with `full` its path. A folder ends in a separator.
pub(crate) fn entry_name(entry: &FolderEntry, full: bool) -> String {
    let name = match entry.path.file_name() {
        Some(name) if !full => name,
        _ => entry.path.as_os_str(),
    };
    let slash = match entry.kind {
        EntryKind::Folder => "\\",
        EntryKind::File | EntryKind::Link => "",
    };
    format!("{}{slash}", one_line(&name.to_string_lossy()))
}

pub(crate) const HOW_TO_FREE: &str = "The space is free only after `cclean clean recycle-bin`.";

/// What would go to the Recycle Bin, in the words of cclean, whatever the plan file says. Empty for
/// an item of another kind.
pub fn block(item: &Item) -> String {
    if item.target != EXPLORE {
        return String::new();
    }
    format!(
        "Move to the Recycle Bin: {}\n  Size: {}\n  What changes: You can restore it in the Recycle \
         Bin. {HOW_TO_FREE}\n",
        one_line(&item.path.to_string_lossy()),
        human_bytes(item.bytes)
    )
}

/// What became of a named file or folder.
pub fn result(item: &RunItem, paint: Paint) -> String {
    let path = one_line(&item.path.to_string_lossy());
    let error = one_line(item.error.as_deref().unwrap_or("no reason given"));
    let line = match item.result {
        ItemResult::Skipped => format!("Left: {path}: {error}"),
        ItemResult::Failed => paint.bad(&format!("Failed: {path}: {error}")),
        ItemResult::Done => format!(
            "In the Recycle Bin: {path}, {}. You can restore it there. {HOW_TO_FREE}",
            human_bytes(item.recycled_bytes.unwrap_or_default())
        ),
    };
    format!("{line}\n")
}
