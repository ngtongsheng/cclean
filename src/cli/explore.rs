//! `explore [folder]`: what is in a folder, or with `--files` the biggest files at any depth,
//! the biggest first. Changes nothing.

use std::path::{Path, PathBuf};

use cclean::{
    EntryKind, FolderEntry, FolderSizes, FoundFile, StartError, find_files, list_folder,
    start_folder,
};
use clap::Args;
use serde::Serialize;

use super::CliError;
use super::output::{self, human_bytes};
use super::session::Session;
use super::style::Paint;
use super::wrap::one_line;

const DEFAULT_LIMIT: usize = 50;
const DEFAULT_MIN_BYTES: u64 = 100 * 1024 * 1024;

#[derive(Debug, Args)]
pub struct ExploreArgs {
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

#[derive(Serialize)]
struct FolderDoc<'a> {
    folder: &'a str,
    bytes: u64,
    total_entries: usize,
    skipped_dirs: u64,
    entries: &'a [FolderEntry],
}

#[derive(Serialize)]
struct FilesDoc<'a> {
    folder: &'a str,
    min_bytes: u64,
    total_matches: usize,
    skipped_dirs: u64,
    files: &'a [FoundFile],
}

pub fn run(args: &ExploreArgs, json: bool, paths: bool) -> Result<(), CliError> {
    if args.min_size.is_some() && !args.files {
        return Err(CliError::Usage("--min-size needs --files".to_owned()));
    }
    let session = Session::from_env()?;
    let named = args
        .folder
        .as_deref()
        .unwrap_or(&session.roots.user_profile);
    let folder = start_folder(named).map_err(refused)?;
    if args.files {
        return run_files(&folder, args, json);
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
        entries: &entries[..shown],
    };
    if json {
        return output::json(&doc);
    }
    output::line(text(&doc, paths, Paint::stdout()).trim_end())
}

fn shown(limit: usize, total: usize) -> usize {
    match limit {
        0 => total,
        limit => limit.min(total),
    }
}

fn run_files(folder: &Path, args: &ExploreArgs, json: bool) -> Result<(), CliError> {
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
        files: &found.files[..shown(args.limit, found.files.len())],
    };
    if json {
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
    for file in doc.files {
        let size = human_bytes(file.bytes);
        let path = one_line(&file.path.to_string_lossy());
        text.push_str(&format!("{size:>10}  {path}\n"));
    }
    text.push_str(&unread(doc.skipped_dirs));
    text
}

fn unread(skipped_dirs: u64) -> String {
    match skipped_dirs {
        0 => String::new(),
        1 => "\n1 folder could not be read.\n".to_owned(),
        count => format!("\n{count} folders could not be read.\n"),
    }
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
    text.push_str(&unread(doc.skipped_dirs));
    text
}
