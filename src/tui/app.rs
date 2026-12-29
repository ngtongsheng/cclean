//! What the app shows and what a key does to it. Nothing here touches the terminal.

use cclean::Disk;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use super::jobs::Answer;
use super::look::{self, Look};
use super::menu::{self, Row};
use crate::cli::output::human_bytes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Menu { marked: usize },
}

pub struct App {
    pub quit: bool,
    rows: &'static [Row],
    look: Look,
    /// The screens that were opened, the one shown last. The menu at the bottom stays.
    screens: Vec<Screen>,
    drive: Option<(String, Disk)>,
    /// Whether the last frame had room only for the request for a larger window.
    small: bool,
}

impl App {
    pub fn new(rows: &'static [Row], look: Look) -> Self {
        Self {
            quit: false,
            rows,
            look,
            screens: vec![Screen::Menu { marked: 0 }],
            drive: None,
            small: false,
        }
    }

    pub fn receive(&mut self, answer: Answer) {
        match answer {
            Answer::Drive(drive) => self.drive = drive,
        }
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
        let Some(screen) = self.screens.last_mut() else {
            return;
        };
        match screen {
            Screen::Menu { .. } if key.code == KeyCode::Char('q') => self.quit = true,
            // What cannot be seen must not be moved or opened.
            _ if self.small => {}
            Screen::Menu { marked } => {
                let last = self.rows.len().saturating_sub(1);
                match key.code {
                    KeyCode::Up => *marked = marked.saturating_sub(1),
                    KeyCode::Down => *marked = last.min(*marked + 1),
                    KeyCode::PageUp | KeyCode::Home => *marked = 0,
                    KeyCode::PageDown | KeyCode::End => *marked = last,
                    KeyCode::Enter | KeyCode::Right => {
                        if let Some(row) = self.rows.get(*marked) {
                            self.screens.push(row.screen);
                        }
                    }
                    KeyCode::Esc | KeyCode::Left if self.screens.len() > 1 => {
                        self.screens.pop();
                    }
                    _ => {}
                }
            }
        }
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        self.small = !look::fits(frame.area());
        if self.small {
            look::too_small(frame);
            return;
        }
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
        match self.screens.last() {
            Some(&Screen::Menu { marked }) => {
                let keys = menu::keys(self.rows);
                let body = look::frame(frame, self.look, "cclean", &free, keys);
                menu::draw(frame, body, self.look, self.rows, marked);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use cclean::Disk;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

    use super::{Answer, App, Look, Row, Screen};

    const ROWS: &[Row] = &[
        Row {
            title: "First",
            hint: "the first thing",
            screen: Screen::Menu { marked: 2 },
        },
        Row {
            title: "Second",
            hint: "the second thing",
            screen: Screen::Menu { marked: 0 },
        },
        Row {
            title: "Third",
            hint: "the third thing",
            screen: Screen::Menu { marked: 0 },
        },
    ];

    fn app() -> App {
        App::new(ROWS, Look::new(false))
    }

    /// The lines on the screen, without their trailing blanks.
    fn draw(app: &mut App, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| app.draw(frame)).unwrap();
        terminal
            .backend()
            .buffer()
            .content()
            .chunks(usize::from(width))
            .map(|line| {
                let text: String = line.iter().map(|cell| cell.symbol()).collect();
                text.trim_end().to_owned()
            })
            .collect()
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
        press(&mut app, KeyCode::Enter);
        assert!(marked(&mut app).contains("Third"));
        press(&mut app, KeyCode::Esc);
        assert!(marked(&mut app).contains("First"));
        press(&mut app, KeyCode::Esc);
        assert!(!app.quit);
        assert!(marked(&mut app).contains("First"));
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
    }
}
