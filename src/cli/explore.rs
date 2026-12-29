//! `explore [folder]`: what is in a folder, the biggest first. Changes nothing.

use std::path::{Path, PathBuf};

use cclean::{EntryKind, FolderEntry, FolderSizes, StartError, list_folder, start_folder};
use clap::Args;
use serde::Serialize;

use super::CliError;
use super::output::{self, human_bytes};
use super::session::Session;
use super::style::Paint;
use super::wrap::one_line;

const DEFAULT_LIMIT: usize = 50;

#[derive(Debug, Args)]
pub struct ExploreArgs {
    /// The folder to list (default: %USERPROFILE%)
    pub folder: Option<PathBuf>,

    /// Maximum entries to show (0 = no limit)
    #[arg(long, default_value_t = DEFAULT_LIMIT)]
    pub limit: usize,
}

#[derive(Serialize)]
struct FolderDoc<'a> {
    folder: &'a str,
    bytes: u64,
    total_entries: usize,
    skipped_dirs: u64,
    entries: &'a [FolderEntry],
}

pub fn run(args: &ExploreArgs, json: bool, paths: bool) -> Result<(), CliError> {
    let session = Session::from_env()?;
    let named = args
        .folder
        .as_deref()
        .unwrap_or(&session.roots.user_profile);
    let folder = start_folder(named).map_err(refused)?;
    let sizes = FolderSizes::read(&folder);
    let entries = list_folder(&folder, &sizes).map_err(|err| unreadable(&folder, &err))?;
    let shown = match args.limit {
        0 => entries.len(),
        limit => limit.min(entries.len()),
    };
    let name = folder.to_string_lossy();
    let doc = FolderDoc {
        folder: &name,
        bytes: entries.iter().map(|entry| entry.bytes).sum(),
        total_entries: entries.len(),
        skipped_dirs: sizes.skipped_dirs(),
        entries: &entries[..shown],
    };
    if json {
        return output::json(&doc);
    }
    output::line(text(&doc, paths, Paint::stdout()).trim_end())
}

fn refused(err: StartError) -> CliError {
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

fn unreadable(folder: &Path, err: &std::io::Error) -> CliError {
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
    for entry in doc.entries {
        let name = match entry.path.file_name() {
            Some(name) if !paths => name,
            _ => entry.path.as_os_str(),
        };
        let slash = match entry.kind {
            EntryKind::Folder => "\\",
            EntryKind::File | EntryKind::Link => "",
        };
        let (size, name) = (human_bytes(entry.bytes), one_line(&name.to_string_lossy()));
        text.push_str(&format!("  {size:>9}  {name}{slash}\n"));
    }
    match doc.total_entries - doc.entries.len() {
        0 => {}
        1 => text.push_str("  and 1 more entry\n"),
        more => text.push_str(&format!("  and {more} more entries\n")),
    }
    match doc.skipped_dirs {
        0 => {}
        1 => text.push_str("\n1 folder could not be read.\n"),
        count => text.push_str(&format!("\n{count} folders could not be read.\n")),
    }
    text
}
