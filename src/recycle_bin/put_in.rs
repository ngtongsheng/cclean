//! Moves something to the bin and looks whether it got there.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::limits::{can_take, measure, real_path};
use super::{Listed, RecycleBin, folder, look, system};

/// What became of a file or folder. The text is one or more sentences for a person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PutIn {
    Moved,
    /// It is where it was, and why.
    StillThere(String),
    /// It is no longer where it was, and it was not found in the bin.
    Lost(String),
}

/// Moves `path` to the bin with all that is in it. What the bin might not take is refused before
/// anything is touched, and nothing is ever deleted instead.
pub fn put_in(bin: &RecycleBin, path: &Path) -> PutIn {
    let (path, before) = match prepare(bin, path) {
        Ok(ready) => ready,
        Err(reason) => return PutIn::StillThere(reason),
    };
    let moved = match bin {
        RecycleBin::Pc => system::put_in(&path),
        RecycleBin::Folder(folder) => folder::put_in(folder, &path),
        RecycleBin::None => Err("There is no Recycle Bin here.".to_owned()),
    };
    let is_gone = matches!(
        fs::symlink_metadata(&path),
        Err(err) if err.kind() == ErrorKind::NotFound
    );
    let is_in_bin = look(bin).map(|after| has_new_entry(&before, &after, &path));
    judge(is_gone, is_in_bin, moved.err())
}

/// The real path, and what is in the bin before.
fn prepare(bin: &RecycleBin, path: &Path) -> Result<(PathBuf, Vec<Listed>), String> {
    let path = real_path(path)?;
    let contents = measure(&path, |_| None)?;
    can_take(bin, &path, contents.bytes, contents.longest_path)?;
    let before = look(bin).map_err(|err| format!("The Recycle Bin could not be read: {err}"))?;
    Ok((path, before))
}

fn has_new_entry(before: &[Listed], after: &[Listed], path: &Path) -> bool {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    after.iter().any(|entry| {
        !before.iter().any(|old| old.path == entry.path)
            && entry
                .original
                .as_deref()
                .is_none_or(|original| lower(original) == lower(path))
    })
}

fn judge(is_gone: bool, is_in_bin: Result<bool, String>, error: Option<String>) -> PutIn {
    let why = error.map_or_else(String::new, |error| format!(" {error}"));
    match (is_gone, is_in_bin) {
        (true, Ok(true)) => PutIn::Moved,
        (true, Ok(false)) => PutIn::Lost(format!(
            "It is gone, but it is not in the Recycle Bin.{why}"
        )),
        (true, Err(err)) => PutIn::Lost(format!(
            "It is gone, and the Recycle Bin could not be read to look for it: {err}{why}"
        )),
        (false, Ok(true)) => PutIn::StillThere(format!(
            "Something is still in its place, but the Recycle Bin has an entry of it too.{why}"
        )),
        (false, _) => PutIn::StillThere(format!("Windows did not move it.{why}")),
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use tempfile::TempDir;

    use super::super::{empty, list};
    use super::*;

    struct Home {
        dir: TempDir,
        bin: RecycleBin,
    }

    impl Home {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let bin = RecycleBin::Folder(dir.path().join("RecycleBin"));
            Self { dir, bin }
        }

        fn file(&self, name: &str, bytes: usize) -> PathBuf {
            let path = self.dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, vec![b'x'; bytes]).unwrap();
            path
        }

        fn stand_in(&self, name: &str, text: &str) {
            let path = self.file(&format!("stand-ins/{name}"), 0);
            fs::write(path, text).unwrap();
        }

        /// Name and size of every entry, in order of name.
        fn entries(&self) -> Vec<(String, u64)> {
            let mut entries: Vec<_> = list(&self.bin)
                .unwrap()
                .into_iter()
                .map(|entry| {
                    let name = entry.path.file_name().unwrap().to_str().unwrap();
                    (name.to_owned(), entry.bytes)
                })
                .collect();
            entries.sort();
            entries
        }

        fn refuses(&self, path: &Path, why: &str) {
            match put_in(&self.bin, path) {
                PutIn::StillThere(reason) => assert!(reason.contains(why), "{reason}"),
                other => panic!("{other:?}"),
            }
            assert!(path.exists());
            assert_eq!(self.entries(), []);
        }
    }

    #[test]
    fn a_file_and_a_folder_with_its_content_are_moved() {
        let home = Home::new();
        let file = home.file("a.txt", 3);
        let deep = home.file("folder/deeper/b.txt", 4);
        home.file("folder/c.txt", 5);
        let folder = home.dir.path().join("folder");

        assert_eq!(put_in(&home.bin, &file), PutIn::Moved);
        assert_eq!(put_in(&home.bin, &folder), PutIn::Moved);

        assert!(!file.exists() && !folder.exists() && !deep.exists());
        assert_eq!(
            home.entries(),
            [("a.txt".to_owned(), 3), ("folder".to_owned(), 9)]
        );
        let moved = home.dir.path().join("RecycleBin/folder/deeper/b.txt");
        assert_eq!(fs::read(moved).unwrap(), b"xxxx");
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let home = Home::new();
        for bytes in 1..=3 {
            let file = home.file("a.txt", bytes);
            assert_eq!(put_in(&home.bin, &file), PutIn::Moved);
        }

        assert_eq!(
            home.entries(),
            [
                ("a (2).txt".to_owned(), 2),
                ("a (3).txt".to_owned(), 3),
                ("a.txt".to_owned(), 1)
            ]
        );
    }

    #[test]
    fn what_reaches_the_limit_is_refused_and_what_stays_below_goes() {
        let home = Home::new();
        home.stand_in("recycle-limits.txt", "10\r\n");
        home.file("big/a.txt", 5);
        home.file("big/deeper/b.txt", 5);
        let small = home.file("small.txt", 9);

        home.refuses(&home.dir.path().join("big"), "10 bytes");
        assert_eq!(put_in(&home.bin, &small), PutIn::Moved);
    }

    #[test]
    fn a_bin_that_is_off_missing_or_unclear_takes_nothing() {
        let mut home = Home::new();
        let file = home.file("a.txt", 1);

        home.stand_in("recycle-limits.txt", "off");
        home.refuses(&file, "turned off");
        home.stand_in("recycle-limits.txt", "a lot");
        home.refuses(&file, "no size");
        home.bin = RecycleBin::None;
        home.refuses(&file, "no Recycle Bin");
    }

    #[test]
    fn a_path_that_is_too_long_is_refused_also_deep_inside() {
        let home = Home::new();
        let file = home.file("a.txt", 1);
        assert_eq!(can_take(&home.bin, &file, 1, 259), Ok(()));
        assert!(can_take(&home.bin, &file, 1, 260).is_err());

        let name = "n".repeat(130);
        home.file(&format!("deep/{name}/{name}/b.txt"), 1);
        home.refuses(&home.dir.path().join("deep"), "characters");
    }

    #[test]
    fn what_does_not_exist_is_an_error_and_no_success() {
        let home = Home::new();
        let gone = home.dir.path().join("gone.txt");

        assert!(matches!(put_in(&home.bin, &gone), PutIn::StillThere(_)));
    }

    #[cfg(windows)]
    #[test]
    fn a_file_in_use_keeps_its_folder_where_it_is() {
        use std::os::windows::fs::OpenOptionsExt;

        let home = Home::new();
        let held = home.file("folder/held.txt", 1);
        let _handle = fs::File::options()
            .read(true)
            .share_mode(0)
            .open(&held)
            .unwrap();

        home.refuses(&home.dir.path().join("folder"), "did not move it");
    }

    #[test]
    fn an_entry_that_vanishes_is_reported_as_lost() {
        let home = Home::new();
        home.stand_in("recycle-lost.txt", "");
        let file = home.file("a.txt", 1);

        match put_in(&home.bin, &file) {
            PutIn::Lost(reason) => assert!(reason.contains("not in the Recycle Bin"), "{reason}"),
            other => panic!("{other:?}"),
        }
        assert!(!file.exists());
    }

    #[test]
    fn a_plan_from_before_does_not_empty_what_was_put_in_later() {
        let home = Home::new();
        home.file("old/a.txt", 1);
        let folder = home.dir.path().join("old");
        let plan_made = SystemTime::now();
        folder_changed(&folder, plan_made - Duration::from_secs(3600));

        assert_eq!(put_in(&home.bin, &folder), PutIn::Moved);

        assert_eq!(empty(&home.bin, plan_made).unwrap().taken, 0);
        assert_eq!(home.entries(), [("old".to_owned(), 1)]);
        let later = SystemTime::now() + Duration::from_secs(2);
        assert_eq!(empty(&home.bin, later).unwrap().taken, 1);
        assert_eq!(home.entries(), []);
    }

    fn folder_changed(folder: &Path, time: SystemTime) {
        folder::set_changed(folder, time).unwrap();
        let changed = fs::metadata(folder).unwrap().modified().unwrap();
        assert!(changed < SystemTime::now() - Duration::from_secs(3000));
    }

    #[test]
    fn only_a_new_entry_from_the_same_place_counts() {
        let entry = |id: &str, original: &str| Listed {
            path: PathBuf::from(id),
            put_in: None,
            original: Some(PathBuf::from(original)),
        };
        let before = [entry("1", "C:/Users/a.txt")];
        let found = |id, original| {
            let after = [entry("1", "C:/Users/a.txt"), entry(id, original)];
            has_new_entry(&before, &after, Path::new("C:/Users/a.txt"))
        };

        assert!(found("2", "C:/users/A.txt"));
        assert!(!found("2", "C:/Users/b.txt"));
        assert!(!found("1", "C:/Users/a.txt"));
    }

    #[test]
    fn only_gone_and_in_the_bin_is_moved() {
        let failed = || Some("No.".to_owned());

        assert_eq!(judge(true, Ok(true), failed()), PutIn::Moved);
        assert!(matches!(judge(true, Ok(false), None), PutIn::Lost(_)));
        assert!(matches!(
            judge(true, Err("No.".to_owned()), None),
            PutIn::Lost(_)
        ));
        assert!(matches!(judge(false, Ok(true), None), PutIn::StillThere(_)));
        assert!(matches!(
            judge(false, Ok(false), None),
            PutIn::StillThere(_)
        ));
    }
}
