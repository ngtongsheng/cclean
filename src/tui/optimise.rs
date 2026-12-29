//! The Optimise screen: the caches to empty and the repairs to run.

use cclean::{Approval, Group, Item, targets};

use super::clean::why_it_asks;
use super::pick::{Entry, Picker};
use super::tick_list::{Part, Row};
use crate::cli::optimise::selection;
use crate::cli::output::human_bytes;

pub fn picker() -> Picker {
    Picker::new("Optimise", selection)
}

/// The ids of all items, the repairs too.
pub fn all_ids() -> Vec<String> {
    targets()
        .filter(|target| target.group == Group::Optimise)
        .map(|target| target.id.to_owned())
        .collect()
}

/// Fills the screen. Ticked are the free items, which `cclean optimise` takes.
pub fn found(picker: &mut Picker, items: &Result<Vec<Item>, String>) {
    let entries = items.iter().flatten().filter_map(entry).collect();
    let notes = items.as_ref().err().into_iter().cloned().collect();
    picker.listed(entries, "Nothing to optimise.", notes);
}

fn entry(item: &Item) -> Option<Entry> {
    let target = targets().find(|target| target.id == item.target)?;
    let free = item.approval == Approval::Free;
    let tag = match (free, target.admin) {
        (true, false) => "",
        (false, false) => "ask",
        (true, true) => "admin",
        (false, true) => "ask, admin",
    };
    let right = match item.bytes {
        0 => String::new(),
        bytes => human_bytes(bytes),
    };
    Some(Entry {
        id: target.id,
        why: format!(
            "{}\n\n{}\n\n{}",
            target.title,
            target.why,
            why_it_asks(item)
        ),
        row: Row {
            heading: None,
            title: target.title.to_owned(),
            right,
            tag,
            details: Vec::new(),
            refusal: None,
            parts: vec![Part {
                bytes: item.bytes,
                ticked: free,
            }],
        },
    })
}

#[cfg(all(test, windows))]
mod tests {
    use std::env;
    use std::fs;
    use std::sync::Arc;

    use cclean::{ItemResult, read_run};
    use ratatui::crossterm::event::KeyCode;

    use crate::cli::optimise::selection;
    use crate::cli::session::Session;
    use crate::tui::test_home::{Driven, TestHome};

    const SPACE: KeyCode = KeyCode::Char(' ');
    const WHY: KeyCode = KeyCode::Char('?');

    fn open(session: Session) -> Driven {
        let mut app = Driven::new(Arc::new(session));
        app.open("Optimise");
        app
    }

    /// A session whose elevated copy is the built cclean, told of the test home by a script.
    fn with_copy(home: &TestHome) -> Session {
        let tests = env::current_exe().unwrap();
        // Where the tests are built lies some folders below the program.
        let cclean = tests
            .ancestors()
            .map(|folder| folder.join("cclean.exe"))
            .find(|path| path.is_file())
            .expect("cclean is built with the tests");
        let at = home.path();
        // It is a test home only with these folders in it.
        for folder in ["LocalAppData", "UserProfile", "AppData"] {
            fs::create_dir_all(at.join(folder)).unwrap();
        }
        let script = at.join("copy.cmd");
        fs::write(
            &script,
            format!(
                "@set \"CCLEAN_HOME={0}\"\r\n@set \"LOCALAPPDATA={0}\\LocalAppData\"\r\n\
                 @set \"USERPROFILE={0}\\UserProfile\"\r\n@set \"APPDATA={0}\\AppData\"\r\n\
                 @\"{1}\" %*\r\n",
                at.display(),
                cclean.display()
            ),
        )
        .unwrap();
        Session {
            program: script,
            ..home.session_with_registry()
        }
    }

    #[test]
    fn the_free_items_are_ticked_as_plan_optimise_takes_them() {
        let home = TestHome::new();
        let session = home.session();
        let planned = selection(&[], &session).unwrap().items;
        let mut app = open(session);

        let lines = app.lines(80, 24);
        let rows: Vec<&String> = lines.iter().filter(|line| line.contains('[')).collect();
        assert_eq!(rows.len(), 5, "{lines:?}");
        assert_eq!(
            rows.iter().filter(|r| r.contains("[x]")).count(),
            planned.len()
        );
        assert!(
            rows[..2]
                .iter()
                .all(|r| r.contains("[x]") && !r.contains("ask"))
        );
        assert!(
            rows[2..]
                .iter()
                .all(|r| r.contains("[ ]") && r.ends_with("ask, admin"))
        );
        for down in [2, 1] {
            (0..down).for_each(|_| app.press(KeyCode::Down));
            app.press(WHY);
            let text = app.text();
            assert!(text.contains("an hour"), "{text}");
            assert!(text.contains("Why it asks: "), "{text}");
            app.press(WHY);
        }
    }

    #[test]
    fn a_repair_runs_its_stand_in_after_y() {
        let home = TestHome::new();
        let stand_ins = home.path().join("stand-ins");
        fs::create_dir_all(&stand_ins).unwrap();
        fs::write(stand_ins.join("trim.txt"), "done").unwrap();
        let mut app = open(with_copy(&home));

        // Only the last item, the trim.
        app.press(SPACE);
        app.press(KeyCode::Down);
        app.press(SPACE);
        app.press(KeyCode::End);
        app.press(SPACE);
        app.yes();

        let run = read_run(&home.session().state, "r1").unwrap();
        assert_eq!(run.items.len(), 1, "{run:?}");
        assert_eq!(run.items[0].target, "trim");
        assert_eq!(run.items[0].result, ItemResult::Done, "{run:?}");
    }
}
