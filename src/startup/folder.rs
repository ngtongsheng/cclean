//! A Startup folder. Windows starts every file of it, so this lists more than the reader of
//! `apps::autostart`, which only takes what `leftovers` can put back.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::apps::{script_program, shortcut_program};

/// A larger shortcut or script is not read for its program.
const LARGEST_PARSED: usize = 1024 * 1024;

pub(super) struct StartupFile {
    pub name: String,
    pub program: Option<PathBuf>,
    /// The digest of all that is in the file.
    pub content: Vec<u8>,
}

#[derive(Default)]
pub(super) struct Folder {
    pub files: Vec<StartupFile>,
    /// Files that are there but cannot be read.
    pub unreadable: u64,
}

pub(super) fn read(folder: &Path) -> io::Result<Folder> {
    let mut found = Folder::default();
    let listed = match fs::read_dir(folder) {
        Ok(listed) => listed,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(found),
        Err(err) => return Err(err),
    };
    for entry in listed {
        match file(&entry?) {
            Ok(file) => found.files.extend(file),
            Err(_) => found.unreadable += 1,
        }
    }
    Ok(found)
}

/// `None` for what Windows does not start: folders, hidden files and `desktop.ini`.
fn file(entry: &fs::DirEntry) -> io::Result<Option<StartupFile>> {
    if is_hidden(&entry.metadata()?) || entry.file_name().eq_ignore_ascii_case("desktop.ini") {
        return Ok(None);
    }
    let path = entry.path();
    // Follows a link; one that leads nowhere starts nothing.
    match fs::metadata(&path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Ok(None),
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    }
    let name = entry
        .file_name()
        .into_string()
        .map_err(|_| io::Error::from(ErrorKind::InvalidData))?;
    let (content, start) = read_content(&path)?;
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    let program = match extension.as_deref() {
        Some("exe") => Some(path),
        Some("lnk") => start.as_deref().and_then(shortcut_program),
        Some("cmd" | "bat") => start
            .as_deref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .and_then(script_program),
        _ => None,
    };
    Ok(Some(StartupFile {
        name,
        program,
        content,
    }))
}

/// The digest of the file, and its bytes when it is small enough to be parsed.
fn read_content(path: &Path) -> io::Result<(Vec<u8>, Option<Vec<u8>>)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut kept = Some(Vec::new());
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let length = file.read(&mut buffer)?;
        if length == 0 {
            return Ok((hasher.finalize().to_vec(), kept));
        }
        hasher.update(&buffer[..length]);
        kept = kept.filter(|bytes| bytes.len() + length <= LARGEST_PARSED);
        if let Some(bytes) = &mut kept {
            bytes.extend_from_slice(&buffer[..length]);
        }
    }
}

#[cfg(windows)]
fn is_hidden(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

#[cfg(not(windows))]
fn is_hidden(_meta: &fs::Metadata) -> bool {
    false
}
