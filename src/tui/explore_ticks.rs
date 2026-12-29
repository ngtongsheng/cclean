//! What is ticked in Explore, by path, for as long as its screen is open.

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::ops::Bound;
use std::path::{Path, PathBuf};

use cclean::FolderSizes;

use super::tick_list::{Part, selected};

/// The ticked files and folders with their sizes. A ticked folder stands for all that is in it, so
/// no path in it has a tick of its own.
#[derive(Default)]
pub struct Ticks(BTreeMap<PathBuf, u64>);

impl Ticks {
    pub fn paths(&self) -> Vec<PathBuf> {
        self.0.keys().cloned().collect()
    }

    pub fn holds(&self, path: &Path) -> bool {
        self.0.contains_key(path)
    }

    /// The ticked folder that `path` lies in.
    pub fn around<'a>(&self, path: &'a Path) -> Option<&'a Path> {
        path.ancestors().skip(1).find(|folder| self.holds(folder))
    }

    /// Whether something in `folder` is ticked.
    fn is_below(&self, folder: &Path) -> bool {
        // Paths are sorted by their parts, so what is in a folder comes right after it.
        self.0
            .range::<Path, _>((Bound::Excluded(folder), Bound::Unbounded))
            .next()
            .is_some_and(|(path, _)| path.starts_with(folder))
    }

    pub fn tick(&mut self, path: &Path, bytes: u64) {
        self.0.retain(|ticked, _| !ticked.starts_with(path));
        self.0.insert(path.to_path_buf(), bytes);
    }

    pub fn untick(&mut self, path: &Path) {
        self.0.remove(path);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Takes over the sizes of a new reading. What is gone has no row any more to untick it.
    pub fn read_again(&mut self, sizes: &FolderSizes) {
        self.0
            .retain(|path, bytes| match fs::symlink_metadata(path) {
                Ok(meta) if meta.is_dir() => {
                    *bytes = sizes.of(path);
                    true
                }
                Ok(meta) => {
                    *bytes = meta.len();
                    true
                }
                Err(err) => err.kind() != ErrorKind::NotFound,
            });
    }

    /// The box of a row: ticked, not ticked, or in part for a folder with ticks in it.
    pub fn parts(&self, path: &Path, bytes: u64) -> Vec<Part> {
        let part = |ticked| Part { bytes, ticked };
        if self.is_below(path) {
            vec![part(true), part(false)]
        } else {
            vec![part(self.holds(path))]
        }
    }

    /// How much is ticked, for the header, or `None` for nothing.
    pub fn selected(&self) -> Option<String> {
        (!self.0.is_empty()).then(|| selected(self.0.len(), self.0.values().sum()))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::Ticks;

    #[test]
    fn a_folder_takes_the_place_of_what_is_ticked_in_it() {
        let mut ticks = Ticks::default();
        for path in ["C:/a/b/c", "C:/a/d", "C:/a.txt", "C:/ab"] {
            ticks.tick(Path::new(path), 10);
        }
        assert!(ticks.is_below(Path::new("C:/a")));
        assert!(!ticks.is_below(Path::new("C:/ab")));
        assert!(!ticks.is_below(Path::new("C:/a/b/c")));

        ticks.tick(Path::new("C:/a"), 100);

        let paths = ticks.paths();
        assert_eq!(paths, ["C:/a", "C:/a.txt", "C:/ab"].map(Path::new));
        assert_eq!(ticks.selected().unwrap(), "3 selected, 120 B");
        assert!(ticks.around(Path::new("C:/a/b/c")).is_some());
        assert_eq!(ticks.around(Path::new("C:/a")), None);
    }
}
