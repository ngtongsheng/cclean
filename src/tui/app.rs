//! What the app shows and what a key does to it. Nothing here touches the terminal.

use std::sync::Arc;

use cclean::Disk;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::clean::Clean;
use super::jobs::{self, Answer, Work};
use super::look::{self, Look};
use super::menu::{self, Opens, Row};
use crate::cli::output::human_bytes;
use crate::cli::session::Session;

enum Screen {
    Clean(Clean),
}

/// A screen on top of the menu.
struct Opened {
    /// Tells its answers from those of a screen that was left.
    reading: u64,
    screen: Screen,
}

pub struct App {
    pub quit: bool,
    rows: &'static [Row],
    look: Look,
    session: Arc<Session>,
    /// The marked row of the menu.
    marked: usize,
    /// The screens that were opened, the one shown last. Below them is the menu.
    screens: Vec<Opened>,
    readings: u64,
    /// What is to run in threads of its own.
    work: Vec<Work>,
    drive: Option<(String, Disk)>,
    /// Whether the last frame had room only for the request for a larger window.
    small: bool,
}

impl App {
    pub fn new(rows: &'static [Row], look: Look, session: Arc<Session>) -> Self {
        let of_drive = Arc::clone(&session);
        Self {
            quit: false,
            rows,
            look,
            session,
            marked: 0,
            screens: Vec::new(),
            readings: 0,
            work: vec![Box::new(move |_| jobs::read_drive(&of_drive))],
            drive: None,
            small: false,
        }
    }

    pub fn take_work(&mut self) -> Vec<Work> {
        std::mem::take(&mut self.work)
    }

    pub fn receive(&mut self, answer: Answer) {
        match answer {
            Answer::Drive(drive) => self.drive = drive,
            Answer::Looking { reading, line } => {
                if let Some(Screen::Clean(clean)) = self.reader(reading) {
                    clean.looking(line);
                }
            }
            Answer::Found { reading, findings } => {
                if let Some(Screen::Clean(clean)) = self.reader(reading) {
                    clean.found(&findings);
                }
            }
        }
    }

    /// The screen that waits for this reading, or `None` when it was left.
    fn reader(&mut self, reading: u64) -> Option<&mut Screen> {
        self.screens
            .iter_mut()
            .find(|opened| opened.reading == reading)
            .map(|opened| &mut opened.screen)
    }

    pub fn key(&mut self, key: KeyEvent) {
        // Windows reports the release of a key too.
        if key.kind == KeyEventKind::Release {
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            self.quit |= matches!(key.code, KeyCode::Char('c' | 'C'));
            return;
        }
        // What cannot be seen must not be moved or opened.
        if self.small {
            self.quit |= key.code == KeyCode::Char('q');
            return;
        }
        let is_left = match self.screens.last_mut() {
            Some(opened) => match &mut opened.screen {
                Screen::Clean(clean) => clean.key(key.code),
            },
            None => {
                self.menu_key(key.code);
                false
            }
        };
        if is_left {
            self.screens.pop();
        }
    }

    fn menu_key(&mut self, code: KeyCode) {
        let last = self.rows.len().saturating_sub(1);
        match code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Up => self.marked = self.marked.saturating_sub(1),
            KeyCode::Down => self.marked = last.min(self.marked + 1),
            KeyCode::PageUp | KeyCode::Home => self.marked = 0,
            KeyCode::PageDown | KeyCode::End => self.marked = last,
            KeyCode::Enter | KeyCode::Right => {
                if let Some(row) = self.rows.get(self.marked) {
                    self.open(row.opens);
                }
            }
            _ => {}
        }
    }

    fn open(&mut self, opens: Opens) {
        self.readings += 1;
        let reading = self.readings;
        let session = Arc::clone(&self.session);
        let screen = match opens {
            Opens::Clean => {
                self.work.push(Box::new(move |updates| {
                    jobs::read_clean(&session, reading, updates)
                }));
                Screen::Clean(Clean::new())
            }
        };
        self.screens.push(Opened { reading, screen });
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        self.small = !look::fits(frame.area());
        if self.small {
            look::too_small(frame);
            return;
        }
        match self.screens.last_mut() {
            Some(opened) => match &mut opened.screen {
                Screen::Clean(clean) => clean.draw(frame, self.look),
            },
            None => self.draw_menu(frame),
        }
    }

    fn draw_menu(&self, frame: &mut Frame) {
        let free = self
            .drive
            .as_ref()
            .map_or_else(String::new, |(name, disk)| {
                format!(
                    "{name} {} free of {}",
                    human_bytes(disk.available),
                    human_bytes(disk.total)
                )
            });
        let body = look::frame(frame, self.look, "cclean", &free, menu::KEYS);
        menu::draw(frame, body, self.look, self.rows, self.marked);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cclean::Disk;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

    use super::{Answer, App, Look, Opens, Row};
    use crate::tui::jobs::Updates;
    use crate::tui::test_home::{TestHome, screen};

    const ROWS: &[Row] = &[
        Row {
            title: "First",
            hint: "the first thing",
            opens: Opens::Clean,
        },
        Row {
            title: "Second",
            hint: "the second thing",
            opens: Opens::Clean,
        },
        Row {
            title: "Third",
            hint: "the third thing",
            opens: Opens::Clean,
        },
    ];

    fn app() -> App {
        in_home(&TestHome::new())
    }

    fn in_home(home: &TestHome) -> App {
        App::new(ROWS, Look::new(false), Arc::new(home.session()))
    }

    /// Does the waiting work here and returns what the threads would have sent.
    fn answers(app: &mut App) -> Vec<Answer> {
        let (updates, sent) = Updates::channel();
        let last: Vec<Answer> = app
            .take_work()
            .into_iter()
            .map(|work| work(&updates))
            .collect();
        sent.try_iter().map(Result::unwrap).chain(last).collect()
    }

    /// The lines on the screen, without their trailing blanks.
    fn draw(app: &mut App, width: u16, height: u16) -> Vec<String> {
        screen(width, height, |frame| app.draw(frame))
    }

    fn press(app: &mut App, code: KeyCode) {
        app.key(KeyEvent::new(code, KeyModifiers::NONE));
    }

    fn marked(app: &mut App) -> String {
        let lines = draw(app, 80, 24);
        lines.into_iter().find(|l| l.starts_with('>')).unwrap()
    }

    #[test]
    fn the_menu_has_a_header_and_a_key_line() {
        let mut app = app();
        let lines = draw(&mut app, 80, 24);
        assert_eq!(lines[0], "cclean");

        let gb = 1024 * 1024 * 1024;
        app.receive(Answer::Drive(Some((
            "C:".to_owned(),
            Disk {
                total: 870 * gb,
                available: 151 * gb,
            },
        ))));
        let lines = draw(&mut app, 80, 24);
        assert!(lines[0].starts_with("cclean "), "{}", lines[0]);
        assert!(
            lines[0].ends_with("C: 151.0 GB free of 870.0 GB"),
            "{}",
            lines[0]
        );
        assert_eq!(lines[1], "-".repeat(80));
        assert_eq!(lines[2], "> First      the first thing");
        assert_eq!(lines[3], "  Second     the second thing");
        assert_eq!(lines[23], "Up/Down move   Enter open   q quit");
    }

    #[test]
    fn moving_stops_at_both_ends() {
        let mut app = app();
        press(&mut app, KeyCode::Up);
        assert!(marked(&mut app).contains("First"));
        for _ in 0..5 {
            press(&mut app, KeyCode::Down);
        }
        assert!(marked(&mut app).contains("Third"));
        press(&mut app, KeyCode::Home);
        assert!(marked(&mut app).contains("First"));
        press(&mut app, KeyCode::End);
        assert!(marked(&mut app).contains("Third"));
    }

    #[test]
    fn back_leads_to_where_one_came_from() {
        let mut app = app();
        press(&mut app, KeyCode::Down);
        press(&mut app, KeyCode::Enter);
        let lines = draw(&mut app, 80, 24);
        assert_eq!(lines[0], "Clean");
        assert_eq!(lines[23], "Esc back");
        press(&mut app, KeyCode::Char('q'));
        assert!(!app.quit, "q quits from the menu only");
        press(&mut app, KeyCode::Esc);
        assert!(marked(&mut app).contains("Second"));
        press(&mut app, KeyCode::Esc);
        assert!(!app.quit);
        assert!(marked(&mut app).contains("Second"));
    }

    #[test]
    fn clean_shows_how_far_it_is_and_then_what_it_found() {
        let home = TestHome::new();
        home.local("Temp/a.tmp", 100);
        let mut app = in_home(&home);
        press(&mut app, KeyCode::Enter);
        assert_eq!(draw(&mut app, 80, 24)[2], "Looking...");

        let mut answers = answers(&mut app);
        let last = answers.pop().unwrap();
        for answer in answers {
            app.receive(answer);
        }
        let line = draw(&mut app, 80, 24)[2].clone();
        assert!(line.starts_with("Looking: "), "{line}");
        assert!(line.ends_with(" done, 100 B found"), "{line}");

        app.receive(last);
        let lines = draw(&mut app, 80, 24);
        assert!(lines[0].ends_with("1 selected, 100 B"), "{}", lines[0]);
        assert_eq!(lines[2], "Free to clean  100 B");
        assert_eq!(lines[3], "> [x] Temp files  100 B");
    }

    #[test]
    fn a_late_answer_of_a_screen_that_was_left_changes_nothing() {
        let home = TestHome::new();
        home.local("Temp/a.tmp", 100);
        let mut app = in_home(&home);
        press(&mut app, KeyCode::Enter);
        let late = answers(&mut app);
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Enter);
        let before = draw(&mut app, 80, 24);

        for answer in late {
            app.receive(answer);
        }

        assert_eq!(draw(&mut app, 80, 24), before);
        for answer in answers(&mut app) {
            app.receive(answer);
        }
        assert_ne!(draw(&mut app, 80, 24), before);
    }

    #[test]
    fn q_and_ctrl_c_quit_and_a_release_does_nothing() {
        let mut released = app();
        for code in [KeyCode::Char('q'), KeyCode::Down] {
            released.key(KeyEvent::new_with_kind(
                code,
                KeyModifiers::NONE,
                KeyEventKind::Release,
            ));
        }
        assert!(!released.quit);
        assert!(marked(&mut released).contains("First"));

        let mut by_q = app();
        press(&mut by_q, KeyCode::Char('q'));
        assert!(by_q.quit);

        let mut by_ctrl_c = app();
        by_ctrl_c.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert!(by_ctrl_c.quit);
    }

    #[test]
    fn a_small_window_only_asks_for_a_larger_one() {
        for (width, height) in [(59, 14), (59, 24), (80, 14)] {
            let mut app = app();
            let text = draw(&mut app, width, height).join(" ");
            assert!(text.contains("larger"), "{text}");
            assert!(!text.contains("First"), "{text}");
            press(&mut app, KeyCode::Down);
            assert!(marked(&mut app).contains("First"));
            draw(&mut app, width, height);
            press(&mut app, KeyCode::Char('q'));
            assert!(app.quit);
        }
        assert!(draw(&mut app(), 60, 15).join(" ").contains("First"));

        let mut app = app();
        press(&mut app, KeyCode::Enter);
        draw(&mut app, 59, 14);
        press(&mut app, KeyCode::Char('q'));
        assert!(app.quit, "the text says that q quits");
    }
}
