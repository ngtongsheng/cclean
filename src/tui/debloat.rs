//! The Debloat screen: the settings that are on and the installed Store apps.

use cclean::{SETTINGS, Setting, SettingsListing, StoreApp, Topic};

use super::pick::{Entry, Picker};
use super::tick_list::{Part, Row};
use crate::cli::debloat::selection;
use crate::cli::wrap::one_line;

/// The installed Store apps of the list, each with whether Windows lets it go, or why they could
/// not be read.
pub type StoreApps = Result<Vec<(&'static StoreApp, bool)>, String>;

pub fn picker() -> Picker {
    Picker::new("Debloat", selection)
}

/// Fills the screen. What is off or not installed has no row.
pub fn found(picker: &mut Picker, settings: &SettingsListing, apps: &StoreApps) {
    let mut entries = Vec::new();
    let mut heading = Some("Store apps".to_owned());
    for (app, removable) in apps.iter().flatten() {
        let tag = if app.store_id.is_some() {
            "can undo"
        } else {
            "cannot undo"
        };
        let mut row = row(heading.take(), app.title, tag);
        if !removable {
            row.refusal = Some("Windows does not let this app be removed on this PC.".to_owned());
        }
        entries.push(entry(app.id, app.title, app.why, app.asks(), row));
    }
    for (topic, name) in [
        (Topic::AdsAndTips, "Ads and tips"),
        (Topic::Tracking, "Tracking"),
        (Topic::AiAndSearch, "AI and search"),
    ] {
        let mut heading = Some(name.to_owned());
        let on = |setting: &&Setting| {
            let is_on = |id| {
                settings
                    .items
                    .iter()
                    .any(|found| found.setting.id == id && !found.off)
            };
            setting.topic == topic && is_on(setting.id)
        };
        for setting in SETTINGS.iter().filter(on) {
            let tag = if setting.admin {
                "can undo, admin"
            } else {
                "can undo"
            };
            let row = row(heading.take(), setting.title, tag);
            entries.push(entry(
                setting.id,
                setting.title,
                setting.why,
                setting.asks,
                row,
            ));
        }
    }
    picker.listed(
        entries,
        "Nothing left to turn off or remove.",
        notes(settings, apps),
    );
}

fn notes(settings: &SettingsListing, apps: &StoreApps) -> Vec<String> {
    let mut notes = Vec::new();
    let off = settings.items.iter().filter(|found| found.off).count();
    if off > 0 {
        notes.push(format!("Off already: {off}."));
    }
    if settings.unreadable > 0 {
        let count = settings.unreadable;
        notes.push(format!("Settings that could not be read: {count}."));
    }
    if let Err(why) = apps {
        let why = why.trim_end_matches('.');
        let line = format!("The Store apps could not be read: {why}.");
        notes.push(one_line(&line));
    }
    notes
}

fn row(heading: Option<String>, title: &str, tag: &'static str) -> Row {
    Row {
        heading,
        title: title.to_owned(),
        right: String::new(),
        tag,
        details: Vec::new(),
        refusal: None,
        // A setting and an app take no space that is counted.
        parts: vec![Part {
            bytes: 0,
            ticked: false,
        }],
    }
}

fn entry(id: &'static str, title: &str, why: &str, asks: &str, row: Row) -> Entry {
    Entry {
        id,
        why: format!("{title}\n\n{why}\n\nWhy it asks: {asks}"),
        row,
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::fs;
    use std::sync::Arc;
    use std::time::SystemTime;

    use cclean::{RunState, SETTINGS, SettingsListing, find_undo, list_settings, read_run};
    use ratatui::crossterm::event::KeyCode;

    use crate::tui::change;
    use crate::tui::jobs::Updates;
    use crate::tui::review::Chosen;
    use crate::tui::test_home::{Driven, TestHome};

    const PHONE: &str = "Microsoft.YourPhone_1.26112.114.0_x64__8wekyb3d8bbwe";
    const MAPS: &str = "Microsoft.WindowsMaps_5.2_x64__8wekyb3d8bbwe";
    const SPACE: KeyCode = KeyCode::Char(' ');

    fn install(home: &TestHome, lines: &[&str]) {
        let folder = home.path().join("stand-ins");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("store-apps.txt"), lines.join("\n")).unwrap();
    }

    fn installed(home: &TestHome) -> String {
        fs::read_to_string(home.path().join("stand-ins/store-apps.txt")).unwrap()
    }

    fn settings(home: &TestHome) -> SettingsListing {
        list_settings(&home.session_with_registry().roots.settings())
    }

    /// The app on its Debloat screen, with all reading done.
    fn open(home: &TestHome) -> Driven {
        let mut app = Driven::new(Arc::new(home.session_with_registry()));
        app.open("Debloat");
        app
    }

    #[test]
    fn a_tick_changes_just_that_and_can_be_undone() {
        let home = TestHome::new();
        install(&home, &[PHONE, MAPS]);
        let before = settings(&home);
        let mut app = open(&home);

        let text = app.text();
        assert!(text.contains("nothing selected yet"), "{text}");
        assert!(!text.contains("[x]"), "{text}");
        app.press(SPACE);
        app.press(KeyCode::End);
        let last = SETTINGS.iter().rfind(|setting| !setting.admin).unwrap();
        while !app.marked().contains(last.title) {
            app.press(KeyCode::Up);
        }
        app.press(SPACE);
        assert!(app.text().contains("2 selected"));
        app.yes();

        let after = settings(&home);
        for (old, new) in before.items.iter().zip(&after.items) {
            let ticked = old.setting.id == last.id;
            assert_eq!(new.off, ticked, "{}", old.setting.id);
        }
        let apps = installed(&home);
        assert_eq!(apps.lines().count(), 1, "{apps}");

        // Neither has a row now.
        app.press(KeyCode::Esc);
        app.open("Debloat");
        let text = app.text_at(120, 80);
        assert!(!text.contains(last.title), "{text}");
        assert!(text.contains("Off already: 1."), "{text}");

        let session = home.session_with_registry();
        let run = read_run(&session.state, "r1").unwrap();
        assert_eq!(run.state, RunState::Done);
        let undo = find_undo(&session.state, &session.roots, &session.place, "r1").unwrap();
        assert_eq!(undo.items.len(), 2);
        let chosen = Chosen {
            items: undo.items,
            made: SystemTime::now(),
            repoint_to: None,
            undo_of: Some("r1".to_owned()),
            not_put_back: undo.left,
        };
        let (updates, _sent) = Updates::channel();
        change::carry_out(&session, 0, &chosen, &updates);
        assert_eq!(settings(&home), before);
        let apps = installed(&home);
        assert!(
            apps.contains("YourPhone") && apps.contains("WindowsMaps"),
            "{apps}"
        );
    }

    #[test]
    fn an_app_that_windows_keeps_cannot_be_ticked() {
        let home = TestHome::new();
        // The stand-in list cannot say that Windows keeps an app, so the screen is filled here.
        let phone = cclean::store_app("phone-link").unwrap();
        let mut picker = super::picker();
        super::found(&mut picker, &settings(&home), &Ok(vec![(phone, false)]));
        picker.key(SPACE);
        let lines = crate::tui::test_home::screen(80, 24, |frame| {
            picker.draw(frame, crate::tui::look::Look::new(false));
        });
        assert!(lines[0].ends_with("nothing selected yet"), "{lines:?}");
        assert!(lines[3].starts_with("> [ ] "), "{lines:?}");
        assert!(
            lines[4].contains("does not let this app be removed"),
            "{lines:?}"
        );
    }

    #[test]
    fn apps_that_cannot_be_read_leave_the_settings_usable() {
        let home = TestHome::new();
        // A folder where the list should be cannot be read.
        fs::create_dir_all(home.path().join("stand-ins/store-apps.txt")).unwrap();
        let mut app = open(&home);

        let text = app.text();
        assert!(text.contains("The Store apps could not be read"), "{text}");
        app.press(SPACE);
        app.yes();
        assert_eq!(settings(&home).items.iter().filter(|f| f.off).count(), 1);
    }
}
