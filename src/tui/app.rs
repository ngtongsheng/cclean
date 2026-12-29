//! What the app shows and what a key does to it. Nothing here touches the terminal.

use std::sync::Arc;
use std::time::SystemTime;

use cclean::{Disk, Item, LEFTOVERS};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::text::Line;

use super::apps::Apps;
use super::change;
use super::clean::Clean;
use super::debloat;
use super::explore::{self, Explore};
use super::history::{self, History, RunShown};
use super::jobs::{self, Answer, Work};
use super::kept_model::{self, KeptModel, Next};
use super::look::{self, Look};
use super::memory::{self, Memory};
use super::menu::{self, Opens, Row};
use super::optimise;
use super::pick::{self, Picker};
use super::result::{Ended, Leave, Working};
use super::review::{Chosen, Reply, Review, Step};
use super::startup::Startup;
use super::status::{self, Status};
use crate::cli::output::human_bytes;
use crate::cli::selection;
use crate::cli::session::Session;

enum Screen {
    Clean(Clean),
    Explore(Explore),
    Apps(Apps),
    Startup(Startup),
    Memory(Memory),
    Status(Status),
    History(History),
    /// One run of the history, with its text.
    Run(Box<RunShown>),
    /// Debloat or Optimise.
    Pick(Picker),
    /// The ticked ids become items, or a waiting plan is read, then the review takes its place.
    Making,
    /// Which model launchers get, between the list and the review.
    KeptModel(KeptModel),
    Review(Review),
    /// Takes the place of its review, and the result takes its place.
    Working(Working),
    Ended(Ended),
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
    /// What a person said yes to, one at a time.
    change: Option<Work>,
    drive: Option<(String, Disk)>,
    /// Whether the last frame had room only for the request for a larger window.
    small: bool,
}

impl App {
    pub fn new(rows: &'static [Row], look: Look, session: Arc<Session>) -> Self {
        let mut app = Self {
            quit: false,
            rows,
            look,
            session,
            marked: 0,
            screens: Vec::new(),
            readings: 0,
            work: Vec::new(),
            change: None,
            drive: None,
            small: false,
        };
        app.read_drive();
        app
    }

    fn read_drive(&mut self) {
        let session = Arc::clone(&self.session);
        self.work
            .push(Box::new(move |_| jobs::read_drive(&session)));
    }

    pub fn take_work(&mut self) -> Vec<Work> {
        std::mem::take(&mut self.work)
    }

    /// The change that is to start. It must run to its end.
    pub fn take_change(&mut self) -> Option<Work> {
        self.change.take()
    }

    pub fn receive(&mut self, answer: Answer) {
        match answer {
            Answer::Drive(drive) => self.drive = drive,
            Answer::Looking { reading, line } => match self.reader(reading) {
                Some(Screen::Clean(clean)) => clean.looking(line),
                Some(Screen::Explore(explore)) => explore.looking(line),
                _ => {}
            },
            Answer::Explored { reading, sizes } => {
                if let Some(Screen::Explore(explore)) = self.reader(reading) {
                    explore.explored(sizes);
                }
                self.check_shown();
            }
            Answer::BigFiles {
                reading,
                folder,
                found,
            } => {
                if let Some(Screen::Explore(explore)) = self.reader(reading) {
                    explore.found_files(&folder, found);
                }
                self.check_shown();
            }
            Answer::Refused { reading, reasons } => {
                if let Some(Screen::Explore(explore)) = self.reader(reading) {
                    explore.checked(reasons);
                }
            }
            Answer::Found {
                reading,
                findings,
                made,
            } => {
                if let Some(Screen::Clean(clean)) = self.reader(reading) {
                    clean.found(&findings, made);
                }
            }
            Answer::Apps { reading, found } => {
                if let Some(Screen::Apps(apps)) = self.reader(reading) {
                    apps.found(found);
                }
            }
            Answer::Startup { reading, found } => {
                if let Some(Screen::Startup(startup)) = self.reader(reading) {
                    startup.found(found);
                }
            }
            Answer::Memory { reading, found } => {
                if let Some(Screen::Memory(memory)) = self.reader(reading) {
                    memory.found(found);
                }
            }
            Answer::Status { reading, text } => {
                if let Some(Screen::Status(status)) = self.reader(reading) {
                    status.found(text);
                }
            }
            Answer::History { reading, found } => {
                if let Some(Screen::History(history)) = self.reader(reading) {
                    history.found(found);
                }
            }
            Answer::Question { reading, found } => {
                if let Some(Screen::Making) = self.reader(reading) {
                    self.screens.pop();
                    self.review_saved(found);
                }
            }
            Answer::Undo { reading, found } => {
                if let Some(Screen::Run(run)) = self.reader(reading) {
                    match found {
                        Ok(chosen) => {
                            run.looked();
                            self.review(chosen, String::new());
                        }
                        Err(why) => run.refused(&why),
                    }
                }
            }
            Answer::Debloat {
                reading,
                settings,
                apps,
            } => {
                if let Some(Screen::Pick(picker)) = self.reader(reading) {
                    debloat::found(picker, &settings, &apps);
                }
            }
            Answer::Optimise { reading, items } => {
                if let Some(Screen::Pick(picker)) = self.reader(reading) {
                    optimise::found(picker, &items);
                }
            }
            Answer::Made {
                reading,
                items,
                made,
            } => {
                if let Some(Screen::Making) = self.reader(reading) {
                    self.screens.pop();
                    match (items, self.explore()) {
                        // Explore says it itself, next to the ticks.
                        (Err(why), Some((_, explore))) => explore.refused(why),
                        (items, _) => self.review_made(items, made),
                    }
                }
            }
            Answer::Prepared { reading, question } => {
                if let Some(Screen::Review(review)) = self.reader(reading) {
                    review.prepared(question);
                }
            }
            Answer::Changing {
                reading,
                done,
                freed_bytes,
            } => {
                if let Some(Screen::Working(working)) = self.reader(reading) {
                    working.is_at(done, freed_bytes);
                }
            }
            Answer::Changed {
                reading,
                text,
                removed_app,
            } => {
                let before = match self.explore() {
                    Some(_) => "the folders",
                    None => "the menu",
                };
                if let Some(screen) = self.reader(reading) {
                    *screen = Screen::Ended(Ended::new(text, removed_app, before));
                }
                self.read_drive();
                if let Some((_, explore)) = self.explore() {
                    let reply = explore.changed();
                    self.follow_explore(reply);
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

    /// True once for each question, when it is on the screen. The caller then throws away the
    /// keys that already wait.
    pub fn starts_to_listen(&mut self) -> bool {
        match self.screens.last_mut().map(|opened| &mut opened.screen) {
            Some(Screen::Review(review)) => review.starts_to_listen(),
            _ => false,
        }
    }

    pub fn key(&mut self, key: KeyEvent) {
        // Windows reports the release of a key too.
        if key.kind == KeyEventKind::Release {
            return;
        }
        let is_ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let is_ctrl_c = is_ctrl && matches!(key.code, KeyCode::Char('c' | 'C'));
        if let Some(Screen::Working(working)) = self.screens.last_mut().map(|o| &mut o.screen) {
            if is_ctrl_c || matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) {
                working.refuse();
            }
            return;
        }
        self.quit |= is_ctrl_c;
        // A letter with one of these is not that letter.
        if is_ctrl || key.modifiers.contains(KeyModifiers::ALT) {
            return;
        }
        // What cannot be seen must not be moved or opened.
        if self.small {
            self.quit |= key.code == KeyCode::Char('q');
            return;
        }
        let Some(opened) = self.screens.last_mut() else {
            self.menu_key(key.code);
            return;
        };
        match &mut opened.screen {
            Screen::Clean(clean) => match clean.key(key.code) {
                Step::Stay => {}
                Step::Back => self.back(),
                Step::Review(chosen) => {
                    let models = clean.models();
                    let next = kept_model::next(chosen, models, &self.session.protected);
                    self.follow(next);
                }
            },
            Screen::Explore(explore) => {
                let reply = explore.key(key.code);
                self.follow_explore(reply);
            }
            Screen::Apps(apps) => match apps.key(key.code) {
                Step::Stay => {}
                Step::Back => self.back(),
                Step::Review(chosen) => self.review(chosen, String::new()),
            },
            Screen::Startup(startup) => match startup.key(key.code) {
                Step::Stay => {}
                Step::Back => self.back(),
                Step::Review(chosen) => self.review(chosen, String::new()),
            },
            Screen::Memory(memory) => match memory.key(key.code) {
                memory::Reply::Stay => {}
                memory::Reply::Back => self.back(),
                memory::Reply::Again => {
                    self.back();
                    self.open(Opens::Memory);
                }
                memory::Reply::Review(chosen) => self.review(chosen, String::new()),
            },
            Screen::Status(status) => match status.key(key.code) {
                status::Reply::Stay => {}
                status::Reply::Back => self.back(),
                status::Reply::Again => {
                    self.back();
                    self.open(Opens::Status);
                }
            },
            Screen::History(history) => match history.key(key.code) {
                history::Reply::Stay => {}
                history::Reply::Back => self.back(),
                history::Reply::Run(run) => {
                    let reading = self.next_reading();
                    let screen = Screen::Run(run);
                    self.screens.push(Opened { reading, screen });
                }
                history::Reply::Question(plan) => {
                    let reading = self.next_reading();
                    let session = Arc::clone(&self.session);
                    self.work.push(Box::new(move |_| {
                        jobs::read_question(&session, reading, &plan)
                    }));
                    let screen = Screen::Making;
                    self.screens.push(Opened { reading, screen });
                }
            },
            Screen::Run(shown) => match shown.key(key.code) {
                history::RunReply::Stay => {}
                history::RunReply::Back => self.back(),
                history::RunReply::Undo(run) => {
                    let reading = opened.reading;
                    let session = Arc::clone(&self.session);
                    self.work
                        .push(Box::new(move |_| jobs::read_undo(&session, reading, &run)));
                }
            },
            Screen::Pick(picker) => match picker.key(key.code) {
                pick::Reply::Stay => {}
                pick::Reply::Back => self.back(),
                pick::Reply::Make(ids) => {
                    let select = picker.select;
                    let reading = self.next_reading();
                    let session = Arc::clone(&self.session);
                    self.work.push(Box::new(move |_| {
                        jobs::make(&session, reading, select, &ids)
                    }));
                    let screen = Screen::Making;
                    self.screens.push(Opened { reading, screen });
                }
            },
            Screen::Making => {
                if matches!(key.code, KeyCode::Esc | KeyCode::Left) {
                    self.back();
                }
            }
            Screen::KeptModel(kept) => match kept.key(key.code) {
                kept_model::Reply::Stay => {}
                kept_model::Reply::Back => self.back(),
                kept_model::Reply::Picked(chosen) => self.review(chosen, String::new()),
            },
            Screen::Review(review) => match review.key(key.code) {
                Reply::Stay => {}
                Reply::Back => self.back(),
                Reply::Yes => self.carry_out(),
            },
            Screen::Working(_) => {}
            // What the screens below show is no longer so. Only Explore reads again by itself.
            Screen::Ended(ended) => match ended.key(key.code) {
                Leave::Stay => {}
                Leave::Back => self
                    .screens
                    .retain(|opened| matches!(opened.screen, Screen::Explore(_))),
                Leave::Leftovers => {
                    self.screens.clear();
                    self.open_clean(Clean::leftovers(), vec![LEFTOVERS]);
                }
            },
        }
    }

    fn back(&mut self) {
        self.screens.pop();
    }

    /// The Explore screen, also below others, and the number of its reading.
    fn explore(&mut self) -> Option<(&mut u64, &mut Explore)> {
        self.screens
            .iter_mut()
            .find_map(|opened| match &mut opened.screen {
                Screen::Explore(explore) => Some((&mut opened.reading, explore)),
                _ => None,
            })
    }

    /// Starts what Explore asks for.
    fn follow_explore(&mut self, reply: explore::Reply) {
        match reply {
            explore::Reply::Stay => {}
            explore::Reply::Back => self.back(),
            explore::Reply::Read(start) => {
                // A new number: what an earlier reading still answers is too old.
                let next = self.next_reading();
                if let Some((reading, _)) = self.explore() {
                    *reading = next;
                }
                self.work.push(Box::new(move |updates| {
                    explore::read(&start, next, updates)
                }));
            }
            explore::Reply::Find(folder) => {
                if let Some((&mut reading, _)) = self.explore() {
                    self.work
                        .push(Box::new(move |_| explore::find(folder, reading)));
                }
            }
            explore::Reply::Make(paths) => {
                let reading = self.next_reading();
                let session = Arc::clone(&self.session);
                self.work.push(Box::new(move |_| {
                    jobs::make_deletes(&session, reading, paths)
                }));
                let screen = Screen::Making;
                self.screens.push(Opened { reading, screen });
            }
        }
        self.check_shown();
    }

    /// Looks up why rows of Explore cannot go. The rows are shown before that is known.
    fn check_shown(&mut self) {
        let Some((&mut reading, explore)) = self.explore() else {
            return;
        };
        let paths = explore.unchecked();
        if !paths.is_empty() {
            let session = Arc::clone(&self.session);
            self.work
                .push(Box::new(move |_| explore::check(&session, reading, paths)));
        }
    }

    fn follow(&mut self, next: Next) {
        match next {
            Next::Review { chosen, left_out } => self.review(chosen, left_out),
            Next::Ask(kept) => {
                let reading = self.next_reading();
                let screen = Screen::KeptModel(kept);
                self.screens.push(Opened { reading, screen });
            }
        }
    }

    fn review(&mut self, chosen: Chosen, left_out: String) {
        let chosen = Arc::new(chosen);
        let reading = self.next_reading();
        if !chosen.items.is_empty() {
            let session = Arc::clone(&self.session);
            let shown = Arc::clone(&chosen);
            self.work.push(Box::new(move |_| {
                change::prepare(&session, reading, &shown)
            }));
        }
        let screen = Screen::Review(Review::new(chosen, left_out));
        self.screens.push(Opened { reading, screen });
    }

    /// The review of a plan that waits, or why nobody can say yes to it.
    fn review_saved(&mut self, found: Result<history::Question, String>) {
        match found {
            Ok(question) => {
                let chosen = Arc::new(question.chosen);
                let review = Review::of_saved(chosen, question.saved, question.text);
                let reading = self.next_reading();
                let screen = Screen::Review(review);
                self.screens.push(Opened { reading, screen });
            }
            Err(why) => self.review_made(Err(why), SystemTime::now()),
        }
    }

    /// The review of the items that a list made, or why there are none.
    fn review_made(&mut self, items: Result<Vec<Item>, String>, made: SystemTime) {
        let chosen = |items| Chosen {
            items,
            made,
            repoint_to: None,
            undo_of: None,
            not_put_back: Vec::new(),
        };
        match items {
            Ok(items) => {
                let left_out = if items.is_empty() {
                    "All that was ticked is off already or not installed.".to_owned()
                } else {
                    String::new()
                };
                self.review(chosen(items), left_out);
            }
            Err(why) => {
                let mut review = Review::new(Arc::new(chosen(Vec::new())), String::new());
                review.prepared(Err(why));
                let reading = self.next_reading();
                let screen = Screen::Review(review);
                self.screens.push(Opened { reading, screen });
            }
        }
    }

    /// Only for a yes in the review on top.
    fn carry_out(&mut self) {
        let Some(opened) = self.screens.last_mut() else {
            return;
        };
        let Screen::Review(review) = &opened.screen else {
            return;
        };
        let chosen = review.chosen();
        let saved = review.saved();
        let reading = opened.reading;
        opened.screen = Screen::Working(Working::new(Arc::clone(&chosen)));
        let session = Arc::clone(&self.session);
        self.change = Some(Box::new(move |updates| match saved {
            Some(saved) => change::carry_out_saved(&session, reading, &chosen, saved, updates),
            None => change::carry_out(&session, reading, &chosen, updates),
        }));
    }

    fn next_reading(&mut self) -> u64 {
        self.readings += 1;
        self.readings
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

    fn open_clean(&mut self, clean: Clean, ids: Vec<&'static str>) {
        let reading = self.next_reading();
        let session = Arc::clone(&self.session);
        self.work.push(Box::new(move |updates| {
            jobs::read_clean(&session, reading, &ids, updates)
        }));
        let screen = Screen::Clean(clean);
        self.screens.push(Opened { reading, screen });
    }

    fn open(&mut self, opens: Opens) {
        let reading = self.next_reading();
        let session = Arc::clone(&self.session);
        let screen = match opens {
            Opens::Clean => return self.open_clean(Clean::new(), selection::clean_ids()),
            Opens::Explore => {
                let start = session.roots.user_profile.clone();
                let screen = Explore::new(start.clone());
                self.work.push(Box::new(move |updates| {
                    explore::read(&start, reading, updates)
                }));
                Screen::Explore(screen)
            }
            Opens::Apps => {
                self.work
                    .push(Box::new(move |_| jobs::read_apps(&session, reading)));
                Screen::Apps(Apps::new())
            }
            Opens::Startup => {
                self.work
                    .push(Box::new(move |_| jobs::read_startup(&session, reading)));
                Screen::Startup(Startup::new())
            }
            Opens::Memory => {
                self.work
                    .push(Box::new(move |_| jobs::read_memory(&session, reading)));
                Screen::Memory(Memory::new())
            }
            Opens::Status => {
                self.work
                    .push(Box::new(move |_| jobs::read_status(&session, reading)));
                Screen::Status(Status::new())
            }
            Opens::History => {
                self.work
                    .push(Box::new(move |_| jobs::read_history(&session, reading)));
                Screen::History(History::new())
            }
            Opens::Debloat => {
                self.work
                    .push(Box::new(move |_| jobs::read_debloat(&session, reading)));
                Screen::Pick(debloat::picker())
            }
            Opens::Optimise => {
                self.work
                    .push(Box::new(move |_| jobs::read_optimise(&session, reading)));
                Screen::Pick(optimise::picker())
            }
        };
        self.screens.push(Opened { reading, screen });
    }

    pub fn draw(&mut self, frame: &mut Frame) {
        self.small = !look::fits(frame.area());
        if self.small {
            let is_working = matches!(
                self.screens.last(),
                Some(Opened {
                    screen: Screen::Working(_),
                    ..
                })
            );
            look::too_small(frame, !is_working);
            return;
        }
        match self.screens.last_mut() {
            Some(opened) => match &mut opened.screen {
                Screen::Clean(clean) => clean.draw(frame, self.look),
                Screen::Explore(explore) => explore.draw(frame, self.look),
                Screen::Apps(apps) => apps.draw(frame, self.look),
                Screen::Startup(startup) => startup.draw(frame, self.look),
                Screen::Memory(memory) => memory.draw(frame, self.look),
                Screen::Status(status) => status.draw(frame, self.look),
                Screen::History(history) => history.draw(frame, self.look),
                Screen::Run(run) => run.draw(frame, self.look),
                Screen::Pick(picker) => picker.draw(frame, self.look),
                Screen::Making => {
                    let body = look::frame(frame, self.look, "Review", "", "Esc back");
                    let line = Line::raw("Looking at what would happen...");
                    frame.render_widget(line, body);
                }
                Screen::KeptModel(kept) => kept.draw(frame, self.look),
                Screen::Review(review) => review.draw(frame, self.look),
                Screen::Working(working) => working.draw(frame, self.look),
                Screen::Ended(ended) => ended.draw(frame, self.look),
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
    use crate::tui::test_home::{TestHome, screen, set_age};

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
    fn a_change_cannot_be_left() {
        let home = TestHome::new();
        set_age(&home.local("Temp/a.tmp", 100), 1);
        let mut app = in_home(&home);
        press(&mut app, KeyCode::Enter);
        for answer in answers(&mut app) {
            app.receive(answer);
        }
        press(&mut app, KeyCode::Enter);
        for answer in answers(&mut app) {
            app.receive(answer);
        }
        draw(&mut app, 80, 24);
        assert!(app.starts_to_listen());
        app.key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::ALT));
        assert!(app.take_change().is_none(), "Alt+y is no y");
        press(&mut app, KeyCode::Char('y'));
        let change = app.take_change().unwrap();
        assert!(!draw(&mut app, 80, 24).join(" ").contains("stopped"));

        let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
        for key in [KeyCode::Esc.into(), KeyCode::Char('q').into(), ctrl_c] {
            app.key(key);
            assert!(!app.quit);
            let text = draw(&mut app, 80, 24).join(" ");
            assert!(text.contains("cannot be stopped halfway"), "{text}");
            let text = draw(&mut app, 59, 14).join(" ");
            assert!(!text.contains("q quits"), "{text}");
            app.key(key);
            assert!(!app.quit);
        }

        let (updates, sent) = Updates::channel();
        let last = change(&updates);
        for answer in sent.try_iter() {
            app.receive(answer.unwrap());
        }
        let lines = draw(&mut app, 80, 24);
        assert_eq!(lines[2], "1 of 1 done, 100 B freed");
        app.receive(last);
        assert_eq!(draw(&mut app, 80, 24)[0], "Result");
        press(&mut app, KeyCode::Char('q'));
        assert!(!app.quit);
        press(&mut app, KeyCode::Esc);
        press(&mut app, KeyCode::Char('q'));
        assert!(app.quit);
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
