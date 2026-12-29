//! The Clean screen: what `cclean check` finds, with tick boxes.

use std::time::SystemTime;

use cclean::{AI_MODELS, Approval, Findings, Item, LEFTOVERS, Target};
use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Text};

use super::look::{self, Look};
use super::review::{Chosen, Step};
use super::tick_list::{Part, Row, TickList};
use crate::cli::check;
use crate::cli::output::human_bytes;
use crate::cli::report::{self, TargetItems};
use crate::cli::wrap::{one_line, wrapped_to};

pub struct Clean {
    state: State,
    /// What is said when nothing was found.
    empty: &'static str,
}

enum State {
    /// The line that says how far it is.
    Reading(String),
    Read(Box<Read>),
}

struct Read {
    list: TickList,
    /// What each row of the list stands for.
    rows: Vec<TargetRow>,
    /// All models that were found, also those that a row of a cache folder counts.
    models: Vec<Item>,
    /// The items of the marked row, when it is open.
    opened: Option<TickList>,
    /// The answer to `?`, until a key closes it.
    why: Option<String>,
    unread: Option<String>,
    empty: &'static str,
    /// The time from before the reading.
    made: SystemTime,
    /// Whether Enter found nothing ticked, until the next key.
    nothing_ticked: bool,
}

/// The items of one target with one kind of approval.
struct TargetRow {
    target: &'static Target,
    items: Vec<Item>,
}

impl Clean {
    pub fn new() -> Self {
        Self {
            state: State::Reading("Looking...".to_owned()),
            empty: "Nothing to clean.",
        }
    }

    /// The screen for a reading of the leftovers alone.
    pub fn leftovers() -> Self {
        Self {
            empty: "The removed apps left nothing behind.",
            ..Self::new()
        }
    }

    pub fn looking(&mut self, line: String) {
        self.state = State::Reading(line);
    }

    /// `made` is the time from before the reading.
    pub fn found(&mut self, findings: &Findings, made: SystemTime) {
        self.state = State::Read(Box::new(Read::new(findings, made, self.empty)));
    }

    /// The models of the reading, ticked or not.
    pub fn models(&self) -> &[Item] {
        match &self.state {
            State::Reading(_) => &[],
            State::Read(read) => &read.models,
        }
    }

    pub fn key(&mut self, code: KeyCode) -> Step {
        match &mut self.state {
            State::Reading(_) => back_or_stay(code),
            State::Read(read) => read.key(code),
        }
    }

    pub fn draw(&mut self, frame: &mut Frame, look: Look) {
        match &mut self.state {
            State::Reading(line) => {
                let body = look::frame(frame, look, "Clean", "", "Esc back");
                frame.render_widget(Line::raw(line.as_str()), body);
            }
            State::Read(read) => read.draw(frame, look),
        }
    }

    #[cfg(test)]
    fn ticked(&self) -> Vec<Item> {
        match &self.state {
            State::Reading(_) => Vec::new(),
            State::Read(read) => read.ticked(),
        }
    }
}

fn back_or_stay(code: KeyCode) -> Step {
    match code {
        KeyCode::Esc | KeyCode::Left => Step::Back,
        _ => Step::Stay,
    }
}

impl Read {
    fn new(findings: &Findings, made: SystemTime, empty: &'static str) -> Self {
        let listed = report::counted(&findings.items);
        let (mut lines, mut rows) = (Vec::new(), Vec::new());
        for (title, free) in report::BLOCKS {
            let is_in_block = |item: &&Item| (item.approval == Approval::Free) == free;
            let block = report::by_target(listed.iter().copied().filter(is_in_block));
            let bytes = block.iter().map(TargetItems::bytes).sum();
            let mut heading = Some(format!("{title}  {}", human_bytes(bytes)));
            for found in block {
                lines.push(Row {
                    heading: heading.take(),
                    title: found.target.title.to_owned(),
                    right: human_bytes(found.bytes()),
                    tag: if free { "" } else { "ask" },
                    details: Vec::new(),
                    refusal: None,
                    parts: found.items.iter().map(|item| part(item, free)).collect(),
                });
                rows.push(TargetRow {
                    target: found.target,
                    items: found.items.into_iter().cloned().collect(),
                });
            }
        }
        Self {
            list: TickList::new(lines),
            rows,
            models: findings
                .items
                .iter()
                .filter(|item| item.target == AI_MODELS)
                .cloned()
                .collect(),
            opened: None,
            why: None,
            unread: check::unread(findings.skipped_dirs),
            empty,
            made,
            nothing_ticked: false,
        }
    }

    fn ticked(&self) -> Vec<Item> {
        let items = self.rows.iter().flat_map(|row| &row.items);
        items
            .zip(self.list.parts())
            .filter(|(_, part)| part.ticked)
            .map(|(item, _)| item.clone())
            .collect()
    }

    /// To the review of all that is ticked, also from an opened row.
    fn review(&mut self) -> Step {
        let items = self.ticked();
        self.nothing_ticked = items.is_empty();
        if self.nothing_ticked {
            return Step::Stay;
        }
        Step::Review(Chosen {
            items,
            made: self.made,
            repoint_to: None,
            undo_of: None,
            not_put_back: Vec::new(),
        })
    }

    fn key(&mut self, code: KeyCode) -> Step {
        self.nothing_ticked = false;
        if self.why.take().is_some() {
            return Step::Stay;
        }
        let marked = self.list.marked();
        let Some(row) = self.rows.get(marked) else {
            return back_or_stay(code);
        };
        if code == KeyCode::Enter {
            return self.review();
        }
        if let Some(items) = &mut self.opened {
            match code {
                KeyCode::Esc | KeyCode::Left => self.opened = None,
                KeyCode::Char('?') => {
                    self.why = row.items.get(items.marked()).map(|item| row.why_item(item));
                }
                _ => {
                    items.key(code);
                    self.list.set_parts(marked, items.parts().collect());
                }
            }
            return Step::Stay;
        }
        match code {
            KeyCode::Esc | KeyCode::Left => return Step::Back,
            KeyCode::Char('?') => self.why = Some(row.why()),
            KeyCode::Right => self.opened = Some(row.open(&self.list, marked)),
            KeyCode::Char(' ') if row.is_picked_one_by_one() => {
                self.opened = Some(row.open(&self.list, marked));
            }
            _ => self.list.key(code),
        }
        Step::Stay
    }

    fn draw(&mut self, frame: &mut Frame, look: Look) {
        let below = self.below();
        let row = self.rows.get(self.list.marked());
        if let Some(why) = &self.why {
            let body = look::frame(frame, look, "Clean", "", "Any key closes this");
            let text = wrapped_to(why, usize::from(body.width));
            frame.render_widget(Text::raw(text), body);
            return;
        }
        if let (Some(row), Some(items)) = (row, &mut self.opened) {
            let title = format!("Clean: {}", row.target.title);
            let keys = if items.can_tick() {
                "Space select   Enter review   ? why   Esc back"
            } else {
                "Enter review   ? why   Esc back"
            };
            let body = look::frame(frame, look, &title, &items.selected(), keys);
            let list = draw_below(frame, body, &below);
            items.draw(frame, list, look);
            return;
        }
        let Some(row) = row else {
            let body = look::frame(frame, look, "Clean", "", "Esc back");
            let list = draw_below(frame, body, &below);
            frame.render_widget(Line::raw(self.empty), list);
            return;
        };
        let keys = if row.is_picked_one_by_one() {
            "Right open   Enter review   ? why   Esc back"
        } else {
            "Space select   Right open   Enter review   ? why   Esc back"
        };
        let body = look::frame(frame, look, "Clean", &self.list.selected(), keys);
        let list = draw_below(frame, body, &below);
        self.list.draw(frame, list, look);
    }

    /// What is said below the list: what could not be read, unless a key needs an answer.
    fn below(&self) -> Option<String> {
        if self.nothing_ticked {
            return Some("Nothing is selected.".to_owned());
        }
        self.unread.clone().filter(|_| self.opened.is_none())
    }
}

/// Draws the lines at the bottom, if there are any, and returns the room above.
pub(super) fn draw_below(frame: &mut Frame, area: Rect, text: &Option<String>) -> Rect {
    let Some(text) = text else {
        return area;
    };
    let height = u16::try_from(text.lines().count()).unwrap_or(u16::MAX);
    let [above, below] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(height)]).areas(area);
    frame.render_widget(Text::raw(text.as_str()), below);
    above
}

impl TargetRow {
    /// These are never ticked as a whole.
    fn is_picked_one_by_one(&self) -> bool {
        [AI_MODELS, LEFTOVERS].contains(&self.target.id)
    }

    /// The list of the items, with the ticks that they have in `list`.
    fn open(&self, list: &TickList, marked: usize) -> TickList {
        let rows = self.items.iter().zip(list.parts_of(marked));
        TickList::new(rows.map(|(item, part)| item_row(item, *part)).collect())
    }

    fn why(&self) -> String {
        let mut reasons: Vec<&str> = self.items.iter().map(report::reason).collect();
        reasons.dedup();
        let reason = match (reasons.as_slice(), self.items.first()) {
            ([_], Some(item)) => why_it_asks(item),
            _ => "Why it asks: each item has its own reason. Right opens them.".to_owned(),
        };
        format!("{}\n\n{}\n\n{reason}", self.target.title, self.target.why)
    }

    fn why_item(&self, item: &Item) -> String {
        let path = one_line(&item.path.to_string_lossy());
        format!("{path}\n\n{}\n\n{}", self.target.why, why_it_asks(item))
    }
}

fn part(item: &Item, ticked: bool) -> Part {
    Part {
        bytes: item.bytes,
        ticked,
    }
}

fn item_row(item: &Item, part: Part) -> Row {
    let model = item.model.as_ref();
    let launchers = model.map_or(&[][..], |model| &model.launchers);
    Row {
        heading: None,
        title: item.path.to_string_lossy().into_owned(),
        // An autostart entry has no size.
        right: if report::is_entry(item) {
            String::new()
        } else {
            human_bytes(item.bytes)
        },
        tag: "",
        details: launchers
            .iter()
            .map(|launcher| format!("used by {}", launcher.display()))
            .collect(),
        refusal: model.and_then(report::running).map(str::to_owned),
        parts: vec![part],
    }
}

pub(super) fn why_it_asks(item: &Item) -> String {
    let reason = one_line(report::reason(item));
    match item.approval {
        Approval::Free => reason,
        Approval::Ask { .. } => format!("Why it asks: {reason}"),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::SystemTime;

    use cclean::{AI_MODELS, Approval, Findings, Item, LEFTOVERS, ModelUse};
    use ratatui::crossterm::event::KeyCode;

    use super::{Clean, Step};
    use crate::cli::action::CleanArgs;
    use crate::cli::{check, selection};
    use crate::tui::look::Look;
    use crate::tui::test_home::{TestHome, screen, set_age};

    fn in_home(home: &TestHome) -> Clean {
        let mut clean = Clean::new();
        let roots = home.session().roots;
        let made = SystemTime::now();
        let found = check::find(&roots, &selection::clean_ids(), |_| {});
        clean.found(&found, made);
        clean
    }

    fn with(items: Vec<Item>, skipped_dirs: u64) -> Clean {
        let mut clean = Clean::new();
        let findings = Findings {
            items,
            skipped_dirs,
        };
        clean.found(&findings, SystemTime::now());
        clean
    }

    fn item(target: &str, path: &str, bytes: u64) -> Item {
        Item {
            target: target.to_owned(),
            path: path.into(),
            bytes,
            newest: None,
            unlisted: false,
            approval: Approval::Ask {
                reason: "Because.".to_owned(),
            },
            model: None,
            app: None,
            autostart: None,
            change: Vec::new(),
            package: None,
            startup: None,
        }
    }

    fn model(path: &str, active: Option<bool>) -> Item {
        Item {
            model: Some(ModelUse {
                active,
                launchers: vec![r"C:\ai\start.bat".into()],
            }),
            ..item(AI_MODELS, path, 1024)
        }
    }

    fn draw(clean: &mut Clean) -> Vec<String> {
        screen(80, 24, |frame| clean.draw(frame, Look::new(false)))
    }

    fn press(clean: &mut Clean, codes: &[KeyCode]) {
        for code in codes {
            let step = clean.key(*code);
            assert!(matches!(step, Step::Stay), "{code:?} left the screen");
        }
    }

    const SPACE: KeyCode = KeyCode::Char(' ');
    const WHY: KeyCode = KeyCode::Char('?');

    #[test]
    fn the_free_rows_are_ticked_as_plan_run_takes_them() {
        let home = TestHome::new();
        home.local("Temp/a.tmp", 100);
        home.local("npm-cache/b.bin", 300);
        home.profile(".cache/torch/model.pt", 600);
        let old = home.profile("projects/old/node_modules/a.js", 40);
        set_age(&old, 10);
        home.profile("projects/fresh/node_modules/a.js", 50);

        let mut clean = in_home(&home);

        let lines = draw(&mut clean);
        assert!(lines[0].starts_with("Clean "), "{}", lines[0]);
        assert!(lines[0].ends_with(" 3 selected, 440 B"), "{}", lines[0]);
        assert_eq!(
            lines[2..10],
            [
                "Free to clean  440 B",
                "> [x] npm cache          300 B",
                "  [x] Temp files         100 B",
                "  [x] node_modules dirs   40 B",
                "Needs your yes  650 B",
                "  [ ] Torch cache        600 B  ask",
                "  [ ] node_modules dirs   50 B  ask",
                "",
            ]
        );
        assert_eq!(
            lines[23],
            "Space select   Right open   Enter review   ? why   Esc back"
        );

        let args = CleanArgs::default();
        let mut planned = selection::items(&args, &home.session(), SystemTime::now(), true)
            .unwrap()
            .items;
        let mut ticked = clean.ticked();
        planned.sort_by(|a, b| a.path.cmp(&b.path));
        ticked.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(ticked, planned);
    }

    #[test]
    fn ticks_of_single_items_show_on_their_row() {
        let mut clean = with(
            vec![
                item("node-modules", r"C:\a\node_modules", 1024),
                item("node-modules", r"C:\b\node_modules", 2048),
            ],
            0,
        );
        press(&mut clean, &[KeyCode::Right]);
        let lines = draw(&mut clean);
        assert!(
            lines[0].starts_with("Clean: node_modules dirs"),
            "{lines:?}"
        );
        assert_eq!(lines[2], r"> [ ] C:\b\node_modules  2.0 KB");
        press(&mut clean, &[KeyCode::Down, SPACE, KeyCode::Esc]);

        let lines = draw(&mut clean);
        assert!(lines[0].ends_with(" 1 selected, 1.0 KB"), "{}", lines[0]);
        assert_eq!(lines[3], "> [-] node_modules dirs  3.0 KB  ask");
        assert_eq!(clean.ticked()[0].path, Path::new(r"C:\a\node_modules"));

        // The ticks are there again in the opened row.
        press(&mut clean, &[KeyCode::Right]);
        assert_eq!(draw(&mut clean)[3], r"  [x] C:\a\node_modules  1.0 KB");
        press(&mut clean, &[KeyCode::Left, SPACE]);
        assert_eq!(clean.ticked().len(), 2);
        press(&mut clean, &[SPACE]);
        assert!(clean.ticked().is_empty());
        assert!(matches!(clean.key(KeyCode::Esc), Step::Back));
    }

    #[test]
    fn models_and_leftovers_are_ticked_one_by_one() {
        for target in [AI_MODELS, LEFTOVERS] {
            let mut clean = with(vec![item(target, r"C:\x\one", 1024)], 0);
            assert_eq!(
                draw(&mut clean)[23],
                "Right open   Enter review   ? why   Esc back"
            );
            press(&mut clean, &[SPACE]);
            assert!(clean.ticked().is_empty());
            assert_eq!(draw(&mut clean)[2], r"> [ ] C:\x\one  1.0 KB");
            press(&mut clean, &[SPACE]);
            assert_eq!(clean.ticked().len(), 1);
        }
    }

    #[test]
    fn a_model_that_may_be_running_cannot_be_ticked() {
        let mut clean = with(
            vec![
                model(r"C:\ai\a.gguf", Some(true)),
                model(r"C:\ai\b.gguf", None),
                model(r"C:\ai\c.gguf", Some(false)),
            ],
            0,
        );
        press(&mut clean, &[KeyCode::Right]);
        assert_eq!(draw(&mut clean)[23], "Enter review   ? why   Esc back");
        press(&mut clean, &[SPACE, KeyCode::Down, SPACE]);
        assert!(clean.ticked().is_empty());
        press(&mut clean, &[KeyCode::Down, SPACE]);
        assert_eq!(clean.ticked()[0].path, Path::new(r"C:\ai\c.gguf"));
        assert_eq!(
            draw(&mut clean)[2..10],
            [
                r"  [ ] C:\ai\a.gguf  1.0 KB",
                r"      used by C:\ai\start.bat",
                "      in use by a running program",
                r"  [ ] C:\ai\b.gguf  1.0 KB",
                r"      used by C:\ai\start.bat",
                "      unknown whether a running program uses it",
                r"> [x] C:\ai\c.gguf  1.0 KB",
                r"      used by C:\ai\start.bat",
            ]
        );
    }

    #[test]
    fn a_model_in_a_listed_cache_counts_once() {
        let mut clean = with(
            vec![
                item("huggingface", r"C:\u\.cache\huggingface", 4096),
                model(r"C:\u\.cache\huggingface\m.safetensors", Some(false)),
            ],
            0,
        );
        let lines = draw(&mut clean);
        assert_eq!(lines[2], "Needs your yes  4.0 KB");
        assert!(!lines.join(" ").contains("AI models"), "{lines:?}");
    }

    #[test]
    fn enter_takes_what_is_ticked_and_says_when_nothing_is() {
        let mut clean = with(
            vec![
                item("node-modules", r"C:\a\node_modules", 1024),
                item("node-modules", r"C:\b\node_modules", 2048),
            ],
            2,
        );
        press(&mut clean, &[KeyCode::Enter]);
        assert_eq!(draw(&mut clean)[22], "Nothing is selected.");
        press(&mut clean, &[KeyCode::Right]);
        assert_eq!(draw(&mut clean)[22], "");
        press(&mut clean, &[KeyCode::Enter]);
        assert_eq!(draw(&mut clean)[22], "Nothing is selected.");

        press(&mut clean, &[SPACE]);
        let Step::Review(chosen) = clean.key(KeyCode::Enter) else {
            panic!("no review");
        };
        assert_eq!(chosen.items, clean.ticked());
        assert_eq!(chosen.items[0].path, Path::new(r"C:\b\node_modules"));
    }

    #[test]
    fn why_is_closed_by_any_key() {
        let mut clean = with(vec![item("torch", r"C:\u\.cache\torch", 1)], 0);
        press(&mut clean, &[WHY]);
        let lines = draw(&mut clean);
        assert_eq!(lines[2], "Torch cache");
        assert!(lines[4].contains("PyTorch"), "{lines:?}");
        assert_eq!(lines[6], "Why it asks: Because.");
        assert_eq!(lines[23], "Any key closes this");

        press(&mut clean, &[KeyCode::Esc]);
        assert!(draw(&mut clean)[3].starts_with("> [ ] Torch cache"));
        press(&mut clean, &[KeyCode::Right, WHY]);
        assert_eq!(draw(&mut clean)[2], r"C:\u\.cache\torch");
        press(&mut clean, &[SPACE]);
        assert!(clean.ticked().is_empty(), "the key only closes the text");
    }

    #[test]
    fn a_control_character_in_a_name_stays_on_its_row() {
        let name = "C:\\x\\a\n> [x] b\x1b[2J\u{9b}c";
        let mut clean = with(vec![item(LEFTOVERS, name, 1)], 0);
        press(&mut clean, &[KeyCode::Right]);
        let lines = draw(&mut clean);
        assert_eq!(lines[2], r"> [ ] C:\x\a > [x] b [2J c  1 B");
        assert_eq!(lines[3], "");
        press(&mut clean, &[WHY]);
        assert_eq!(draw(&mut clean)[2], r"C:\x\a > [x] b [2J c");
    }

    #[test]
    fn nothing_found_is_said_and_so_is_what_could_not_be_read() {
        let mut clean = in_home(&TestHome::new());
        assert_eq!(draw(&mut clean)[2..4], ["Nothing to clean.", ""]);
        press(&mut clean, &[SPACE, WHY, KeyCode::Right]);
        assert!(matches!(clean.key(KeyCode::Esc), Step::Back));

        let mut clean = with(Vec::new(), 3);
        let lines = draw(&mut clean);
        assert_eq!(lines[2], "Nothing to clean.");
        assert_eq!(lines[22], "Folders that could not be read: 3.");
    }
}
