use std::fs::{self, Metadata};

use jwalk::DirEntry;

pub(crate) fn is_link_entry(entry: &DirEntry<((), ())>) -> bool {
    if entry.file_type().is_symlink() {
        return true;
    }
    if entry.file_type().is_dir() {
        return fs::symlink_metadata(entry.path())
            .map(|meta| is_link(&meta))
            .unwrap_or(false);
    }
    false
}

pub(crate) fn is_link(meta: &Metadata) -> bool {
    meta.file_type().is_symlink() || is_reparse_point(meta)
}

#[cfg(windows)]
fn is_reparse_point(meta: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

#[cfg(not(windows))]
fn is_reparse_point(_meta: &Metadata) -> bool {
    false
}
