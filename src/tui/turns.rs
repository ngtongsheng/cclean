//! The loop of the app: it starts work, takes answers, draws and hands on one key a turn.

use std::io;
use std::time::Duration;

use ratatui::Terminal;
use ratatui::backend::Backend;
use ratatui::crossterm::event::{self, Event, KeyEvent};

use super::app::App;
use super::jobs::Jobs;

/// How long to wait for a key before looking for answers again.
const TICK: Duration = Duration::from_millis(100);

/// Where the keys come from.
pub trait Keys {
    /// The next key. `None` when none came in time, or something that is no key.
    fn next(&mut self, wait: Duration) -> io::Result<Option<KeyEvent>>;

    /// Throws away all keys that already wait.
    fn drop_waiting(&mut self) -> io::Result<()>;
}

/// The keys of the terminal that the app runs in.
pub struct TerminalKeys;

impl Keys for TerminalKeys {
    fn next(&mut self, wait: Duration) -> io::Result<Option<KeyEvent>> {
        if !event::poll(wait)? {
            return Ok(None);
        }
        Ok(match event::read()? {
            Event::Key(key) => Some(key),
            _ => None,
        })
    }

    fn drop_waiting(&mut self) -> io::Result<()> {
        while event::poll(Duration::ZERO)? {
            event::read()?;
        }
        Ok(())
    }
}

/// Runs until the user quits.
pub fn run<B: Backend>(
    app: &mut App,
    terminal: &mut Terminal<B>,
    keys: &mut impl Keys,
) -> io::Result<()>
where
    B::Error: Send + Sync + 'static,
{
    let mut jobs = Jobs::new();
    let mut result = Ok(());
    while result.is_ok() && !app.quit {
        result = turn(app, &mut jobs, terminal, keys);
    }
    // Only an error can end the app during a change, and the change must still run to its end.
    jobs.finish_change();
    result
}

fn turn<B: Backend>(
    app: &mut App,
    jobs: &mut Jobs,
    terminal: &mut Terminal<B>,
    keys: &mut impl Keys,
) -> io::Result<()>
where
    B::Error: Send + Sync + 'static,
{
    for work in app.take_work() {
        jobs.spawn(work);
    }
    if let Some(change) = app.take_change() {
        jobs.spawn_change(change);
    }
    while let Some(answer) = jobs.next_answer() {
        // The panic hook of that thread has restored the terminal already, so the app cannot go
        // on.
        let answer = answer.map_err(|lost| io::Error::other(format!("{lost}; see above")))?;
        app.receive(answer);
    }
    terminal
        .draw(|frame| app.draw(frame))
        .map_err(io::Error::other)?;
    if app.starts_to_listen() {
        keys.drop_waiting()?;
    }
    if let Some(key) = keys.next(TICK)? {
        app.key(key);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::fs::{self, File};
    use std::io;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    use super::{App, Jobs, Keys, turn};
    use crate::cli::style::Paint;
    use crate::cli::{action, check, selection};
    use crate::tui::jobs::Updates;
    use crate::tui::look::Look;
    use crate::tui::menu;
    use crate::tui::test_home::{TestHome, lines_of, set_age};

    const SPACE: KeyCode = KeyCode::Char(' ');
    const YES: KeyCode = KeyCode::Char('y');

    /// Keys that wait to be read.
    #[derive(Default)]
    struct Waiting(VecDeque<KeyCode>);

    impl Keys for Waiting {
        fn next(&mut self, _: Duration) -> io::Result<Option<KeyEvent>> {
            let key = self.0.pop_front();
            if key.is_none() {
                thread::sleep(Duration::from_millis(1));
            }
            Ok(key.map(|code| KeyEvent::new(code, KeyModifiers::NONE)))
        }

        fn drop_waiting(&mut self) -> io::Result<()> {
            self.0.clear();
            Ok(())
        }
    }

    /// The app as a person at a terminal has it, in a temporary home.
    struct Running {
        app: App,
        jobs: Jobs,
        terminal: Terminal<TestBackend>,
        keys: Waiting,
    }

    impl Running {
        fn new(home: &TestHome, height: u16) -> Self {
            Self {
                app: App::new(menu::ROWS, Look::new(false), Arc::new(home.session())),
                jobs: Jobs::new(),
                terminal: Terminal::new(TestBackend::new(80, height)).unwrap(),
                keys: Waiting::default(),
            }
        }

        /// With the list of Clean read.
        fn at_clean(home: &TestHome, height: u16) -> Self {
            let mut running = Self::new(home, height);
            running.press(&[KeyCode::Enter]);
            running.until("Enter review");
            running
        }

        fn turn(&mut self) {
            turn(
                &mut self.app,
                &mut self.jobs,
                &mut self.terminal,
                &mut self.keys,
            )
            .unwrap();
        }

        /// Has the keys read, one a turn.
        fn press(&mut self, codes: &[KeyCode]) {
            self.keys.0.extend(codes);
            while !self.keys.0.is_empty() {
                self.turn();
            }
            self.turn();
        }

        fn lines(&self) -> Vec<String> {
            lines_of(&self.terminal)
        }

        fn text(&self) -> String {
            self.lines().join("\n")
        }

        fn until(&mut self, text: &str) {
            let end = Instant::now() + Duration::from_secs(30);
            while !self.text().contains(text) {
                assert!(Instant::now() < end, "no {text:?} in\n{}", self.text());
                self.turn();
            }
        }
    }

    fn old_file(path: PathBuf) -> PathBuf {
        set_age(&path, 1);
        path
    }

    fn saved(home: &TestHome, folder: &str) -> usize {
        fs::read_dir(home.path().join("state").join(folder)).map_or(0, Iterator::count)
    }

    #[test]
    fn a_yes_deletes_what_is_ticked_and_nothing_else() {
        let home = TestHome::new();
        let temp = old_file(home.local("Temp/a.tmp", 100));
        let dump = old_file(home.local("CrashDumps/b.dmp", 200));
        let mut running = Running::at_clean(&home, 24);
        // The largest is on top.
        assert!(running.text().contains("> [x] Crash dumps"));
        running.press(&[SPACE, KeyCode::Enter]);
        running.until("y do it");
        assert_eq!(saved(&home, "plans"), 0, "a plan before the yes");
        assert!(!running.text().contains("Crash dumps"));

        running.press(&[YES]);
        running.until("Esc back to the menu");
        assert!(running.lines()[2].contains("Freed"), "{}", running.text());
        assert!(!temp.exists());
        assert!(dump.exists());
        assert_eq!((saved(&home, "plans"), saved(&home, "runs")), (1, 1));

        running.press(&[KeyCode::Esc]);
        assert!(running.text().contains("q quit"));
        running.press(&[KeyCode::Enter]);
        running.until("Enter review");
        assert!(running.text().contains("Crash dumps"));
        assert!(!running.text().contains("Temp files"), "an old list");
    }

    #[test]
    fn without_a_yes_nothing_happens() {
        let home = TestHome::new();
        let temp = old_file(home.local("Temp/a.tmp", 100));
        for key in [
            KeyCode::Enter,
            SPACE,
            KeyCode::Esc,
            KeyCode::Left,
            KeyCode::Char('n'),
        ] {
            let mut running = Running::at_clean(&home, 24);
            running.press(&[KeyCode::Enter]);
            running.until("y do it");
            running.press(&[key]);
            assert!(running.text().contains("[x] Temp files"), "{key:?}");

            // Both at once, as from a key that is held down.
            running.press(&[KeyCode::Enter, key]);
            thread::sleep(Duration::from_millis(20));
            running.turn();
            assert!(temp.exists());
            assert_eq!((saved(&home, "plans"), saved(&home, "runs")), (0, 0));
        }
    }

    #[test]
    fn a_key_from_before_the_review_was_drawn_is_no_yes() {
        let home = TestHome::new();
        let temp = old_file(home.local("Temp/a.tmp", 100));
        let mut running = Running::at_clean(&home, 24);
        running.app.key(KeyCode::Enter.into());
        // The text is ready before the next drawing.
        let (updates, _sent) = Updates::channel();
        for work in running.app.take_work() {
            running.app.receive(work(&updates));
        }
        running.keys.0.extend([YES, YES]);
        running.turn();
        running.turn();
        assert!(running.text().contains("y do it"));
        assert!(running.app.take_change().is_none());
        assert!(temp.exists());

        running.press(&[YES]);
        running.until("Esc back to the menu");
        assert!(!temp.exists());
    }

    /// Its installers need an old time of creation, which only Windows lets one set.
    #[cfg(windows)]
    #[test]
    fn a_long_review_takes_no_yes_before_its_end_was_seen() {
        use std::fs::FileTimes;
        use std::os::windows::fs::FileTimesExt;
        use std::time::SystemTime;

        let home = TestHome::new();
        let mut files = Vec::new();
        for number in 10..30 {
            let file = home.profile(&format!("Downloads/{number}.msi"), 100);
            let then = SystemTime::now() - Duration::from_secs(40 * 24 * 60 * 60);
            let times = FileTimes::new().set_created(then).set_modified(then);
            let opened = File::options().write(true).open(&file).unwrap();
            opened.set_times(times).unwrap();
            files.push(file);
        }
        let mut running = Running::at_clean(&home, 15);
        running.press(&[SPACE, KeyCode::Enter]);
        running.until("to read first");
        running.press(&[YES, KeyCode::Down, YES]);
        assert!(
            running.text().contains("to read first"),
            "{}",
            running.text()
        );
        assert!(files.iter().all(|file| file.exists()));

        running.press(&[KeyCode::End, KeyCode::Home]);
        assert!(running.text().contains("y do it"));
        running.press(&[YES]);
        running.until("Esc back to the menu");
        assert!(!files.iter().any(|file| file.exists()));
    }

    #[test]
    fn a_file_that_changes_before_the_yes_stays_and_is_reported() {
        let home = TestHome::new();
        let temp = old_file(home.local("Temp/a.tmp", 100));
        let mut running = Running::at_clean(&home, 24);
        running.press(&[KeyCode::Enter]);
        running.until("y do it");
        fs::write(&temp, "new").unwrap();
        running.press(&[YES]);
        running.until("Esc back to the menu");
        assert!(temp.exists());
        assert!(running.text().contains("changed"), "{}", running.text());
    }

    #[test]
    fn a_change_of_another_cclean_is_said_and_the_app_goes_on() {
        let home = TestHome::new();
        let temp = old_file(home.local("Temp/a.tmp", 100));
        let state = home.path().join("state");
        fs::create_dir_all(&state).unwrap();
        let lock = File::create(state.join("change.lock")).unwrap();
        lock.lock().unwrap();
        let mut running = Running::at_clean(&home, 24);
        running.press(&[KeyCode::Enter]);
        running.until("y do it");
        running.press(&[YES]);
        running.until("Esc back to the menu");
        let text = running.text();
        assert!(text.contains("another cclean"), "{text}");
        assert!(text.contains("Nothing was changed."), "{text}");
        assert!(temp.exists());
        assert_eq!(saved(&home, "runs"), 0);

        drop(lock);
        running.press(&[KeyCode::Esc, KeyCode::Enter]);
        running.until("Enter review");
        running.press(&[KeyCode::Enter]);
        running.until("y do it");
        running.press(&[YES]);
        running.until("Freed");
        assert!(!temp.exists());
    }

    #[test]
    fn the_review_has_the_text_of_the_command() {
        let home = TestHome::new();
        old_file(home.local("Temp/a.tmp", 100));
        old_file(home.local("CrashDumps/b.dmp", 200));
        let session = home.session();
        let findings = check::find(&session.roots, &selection::clean_ids(), |_| {});
        let said = action::preview(&session, &findings.items, None, false, Paint::none()).unwrap();

        let mut running = Running::at_clean(&home, 24);
        running.press(&[KeyCode::Enter]);
        running.until("y do it");
        let lines = running.lines();
        let shown = lines[2..23].join("\n");
        assert_eq!(shown.trim_end(), said.trim_end());
    }
}
