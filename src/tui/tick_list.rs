//! A list with tick boxes. It knows its rows, not what they stand for.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::look::Look;
use crate::cli::output::human_bytes;
use crate::cli::wrap::{one_line, wrapped_to};

/// In front of the lines below a title.
const INDENT: &str = "      ";

pub struct Row {
    /// Stands above the row and begins a block.
    pub heading: Option<String>,
    pub title: String,
    pub right: String,
    pub tag: &'static str,
    /// Lines below the title.
    pub details: Vec<String>,
    /// Why the row cannot be ticked. Without a reason it can.
    pub refusal: Option<String>,
    /// What a tick takes, at least one.
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    pub bytes: u64,
    pub ticked: bool,
}

pub struct TickList {
    rows: Vec<Row>,
    marked: usize,
    /// The first line that is shown.
    top: usize,
    /// The row of each line, as last drawn, and the lines that had room.
    lines: Vec<usize>,
    height: usize,
}

/// One line on the screen.
enum Piece {
    Heading,
    Title,
    Detail(usize),
    Refusal(String),
}

impl TickList {
    pub fn new(mut rows: Vec<Row>) -> Self {
        for row in rows.iter_mut().filter(|row| row.refusal.is_some()) {
            row.parts.iter_mut().for_each(|part| part.ticked = false);
        }
        Self {
            rows,
            marked: 0,
            top: 0,
            lines: Vec::new(),
            height: 0,
        }
    }

    /// The row under the cursor.
    pub fn marked(&self) -> usize {
        self.marked
    }

    /// Moves the cursor to this row, or to the last one.
    pub fn mark(&mut self, row: usize) {
        self.marked = row.min(self.rows.len().saturating_sub(1));
    }

    /// Whether Space does something on the marked row.
    pub fn can_tick(&self) -> bool {
        self.rows
            .get(self.marked)
            .is_some_and(|row| row.refusal.is_none())
    }

    /// Why the marked row cannot be ticked.
    pub fn refusal(&self) -> Option<&str> {
        self.rows.get(self.marked)?.refusal.as_deref()
    }

    pub fn set_refusal(&mut self, row: usize, refusal: Option<String>) {
        if let Some(row) = self.rows.get_mut(row) {
            row.refusal = refusal;
        }
    }

    pub fn parts(&self) -> impl Iterator<Item = Part> {
        self.rows.iter().flat_map(|row| row.parts.iter().copied())
    }

    pub fn parts_of(&self, row: usize) -> &[Part] {
        self.rows.get(row).map_or(&[], |row| &row.parts)
    }

    /// Takes over the parts of a row that was changed elsewhere.
    pub fn set_parts(&mut self, row: usize, parts: Vec<Part>) {
        if let Some(row) = self.rows.get_mut(row) {
            row.parts = parts;
        }
    }

    /// Takes over the right column of a row whose tick changed what it says.
    pub fn set_right(&mut self, row: usize, right: String) {
        if let Some(row) = self.rows.get_mut(row) {
            row.right = right;
        }
    }

    /// How much is ticked, for the header.
    pub fn selected(&self) -> String {
        let ticked = || self.parts().filter(|part| part.ticked);
        let bytes: u64 = ticked().map(|part| part.bytes).sum();
        selected(ticked().count(), bytes)
    }

    pub fn key(&mut self, code: KeyCode) {
        let last = self.rows.len().saturating_sub(1);
        match code {
            KeyCode::Up => self.marked = self.marked.saturating_sub(1),
            KeyCode::Down => self.marked = last.min(self.marked + 1),
            KeyCode::PageUp => {
                let above = self.marked.saturating_sub(1);
                let line = self.marked_line().saturating_sub(self.page());
                self.marked = above.min(self.row_at(line));
            }
            KeyCode::PageDown => {
                let below = last.min(self.marked + 1);
                let line = self.marked_line() + self.page();
                self.marked = below.max(self.row_at(line));
            }
            KeyCode::Home => self.marked = 0,
            KeyCode::End => self.marked = last,
            KeyCode::Char(' ') => self.toggle(),
            _ => {}
        }
    }

    /// Ticks all of the marked row, or clears it when all is ticked.
    fn toggle(&mut self) {
        let Some(row) = self.rows.get_mut(self.marked) else {
            return;
        };
        if row.refusal.is_none() {
            let ticked = !row.parts.iter().all(|part| part.ticked);
            row.parts.iter_mut().for_each(|part| part.ticked = ticked);
        }
    }

    fn page(&self) -> usize {
        self.height.saturating_sub(1)
    }

    fn marked_line(&self) -> usize {
        let is_marked = |row: &usize| *row == self.marked;
        self.lines.iter().position(is_marked).unwrap_or(0)
    }

    /// The row of a line, or the last one. Before anything was drawn that is the marked one.
    fn row_at(&self, line: usize) -> usize {
        let row = self.lines.get(line).or(self.lines.last());
        row.copied().unwrap_or(self.marked)
    }

    pub fn draw(&mut self, frame: &mut Frame, area: Rect, look: Look) {
        let width = usize::from(area.width);
        let pieces = self.pieces(width);
        self.lines = pieces.iter().map(|(row, _)| *row).collect();
        self.height = usize::from(area.height);
        self.scroll();

        let widest = |text: fn(&Row) -> &str| self.rows.iter().map(|row| columns(text(row))).max();
        let right = widest(|row| &row.right).unwrap_or(0);
        let tag = widest(|row| row.tag).unwrap_or(0);
        // The cursor, the box and the gaps.
        let room = width.saturating_sub(2 + 4 + 2 + right + 2 + tag);
        let title = widest(|row| &row.title).unwrap_or(0).min(room);

        for ((index, piece), line) in pieces.iter().skip(self.top).zip(area.rows()) {
            let row = &self.rows[*index];
            let is_marked = *index == self.marked;
            let (text, style) = match piece {
                Piece::Heading => (
                    one_line(row.heading.as_deref().unwrap_or_default()),
                    look.heading(),
                ),
                Piece::Title => {
                    let sign = if is_marked { ">" } else { " " };
                    let name = cut_middle(&one_line(&row.title), title);
                    let gap = " ".repeat(title.saturating_sub(columns(&name)));
                    let text = format!(
                        "{sign} {} {name}{gap}  {:>right$}  {}",
                        row.mark(),
                        row.right,
                        row.tag
                    );
                    let style = if is_marked {
                        look.marked()
                    } else {
                        Style::new()
                    };
                    (text, style)
                }
                Piece::Detail(detail) => {
                    let room = width.saturating_sub(INDENT.len());
                    let detail = cut_middle(&one_line(&row.details[*detail]), room);
                    (format!("{INDENT}{detail}"), Style::new())
                }
                Piece::Refusal(text) => (text.clone(), Style::new()),
            };
            frame.render_widget(Line::styled(text, style), line);
        }
    }

    /// All lines with the row that each belongs to.
    fn pieces(&self, width: usize) -> Vec<(usize, Piece)> {
        let mut pieces = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            if row.heading.is_some() {
                pieces.push((index, Piece::Heading));
            }
            pieces.push((index, Piece::Title));
            pieces.extend((0..row.details.len()).map(|detail| (index, Piece::Detail(detail))));
            if let Some(why) = &row.refusal {
                let text = wrapped_to(&format!("{INDENT}{}", one_line(why)), width);
                let lines = text.lines().map(|line| Piece::Refusal(line.to_owned()));
                pieces.extend(lines.map(|line| (index, line)));
            }
        }
        pieces
    }

    /// Moves the window as little as needed to show all lines of the marked row.
    fn scroll(&mut self) {
        let first = self.marked_line();
        let count = self.lines.iter().filter(|row| **row == self.marked).count();
        let lowest = (first + count).saturating_sub(self.height);
        let end = self.lines.len().saturating_sub(self.height);
        self.top = self.top.max(lowest).min(first).min(end);
    }
}

impl Row {
    fn mark(&self) -> &'static str {
        let ticked = self.parts.iter().filter(|part| part.ticked).count();
        match ticked {
            0 => "[ ]",
            count if count == self.parts.len() => "[x]",
            _ => "[-]",
        }
    }
}

/// How much is ticked, in words.
pub(super) fn selected(count: usize, bytes: u64) -> String {
    match (count, bytes) {
        (0, _) => "nothing selected yet".to_owned(),
        (count, 0) => format!("{count} selected"),
        (count, bytes) => format!("{count} selected, {}", human_bytes(bytes)),
    }
}

fn columns(text: &str) -> usize {
    Span::raw(text).width()
}

/// Leaves out the middle of what is too long: of a path the start and the end say most.
pub(super) fn cut_middle(text: &str, room: usize) -> String {
    const GAP: &str = "...";
    if columns(text) <= room {
        return text.to_owned();
    }
    let room = room.saturating_sub(GAP.len());
    let head = fitting(text.chars(), room / 2);
    let tail = fitting(text.chars().rev(), room - columns(&head));
    let tail: String = tail.chars().rev().collect();
    format!("{head}{GAP}{tail}")
}

/// The first letters that have room.
fn fitting(letters: impl Iterator<Item = char>, room: usize) -> String {
    let mut used = 0;
    letters
        .take_while(|letter| {
            used += columns(letter.encode_utf8(&mut [0; 4]));
            used <= room
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::KeyCode;

    use super::{Part, Row, TickList, cut_middle};
    use crate::tui::look::Look;
    use crate::tui::test_home::screen;

    fn row(title: &str, sizes: &[u64]) -> Row {
        let part = |bytes: &u64| Part {
            bytes: *bytes,
            ticked: false,
        };
        Row {
            heading: None,
            title: title.to_owned(),
            right: String::new(),
            tag: "",
            details: Vec::new(),
            refusal: None,
            parts: sizes.iter().map(part).collect(),
        }
    }

    fn draw(list: &mut TickList, width: u16, height: u16) -> Vec<String> {
        screen(width, height, |frame| {
            list.draw(frame, frame.area(), Look::new(false));
        })
    }

    #[test]
    fn a_row_that_cannot_be_ticked_stays_empty_and_says_why() {
        let mut refused = row("Busy", &[5]);
        refused.refusal = Some("A running program uses it.".to_owned());
        refused.parts[0].ticked = true;
        let mut list = TickList::new(vec![refused]);

        list.key(KeyCode::Char(' '));

        assert!(!list.can_tick());
        assert_eq!(list.selected(), "nothing selected yet");
        let lines = draw(&mut list, 60, 15);
        assert_eq!(lines[0], "> [ ] Busy");
        assert_eq!(lines[1], "      A running program uses it.");
    }

    #[test]
    fn space_ticks_all_of_a_row_and_then_clears_it() {
        let mut list = TickList::new(vec![row("Caches", &[1024, 2048])]);
        assert_eq!(draw(&mut list, 60, 15)[0], "> [ ] Caches");

        let part = |bytes, ticked| Part { bytes, ticked };
        list.set_parts(0, vec![part(1024, true), part(2048, false)]);
        assert_eq!(draw(&mut list, 60, 15)[0], "> [-] Caches");
        assert_eq!(list.selected(), "1 selected, 1.0 KB");

        list.key(KeyCode::Char(' '));
        assert_eq!(draw(&mut list, 60, 15)[0], "> [x] Caches");
        assert_eq!(list.selected(), "2 selected, 3.0 KB");

        list.key(KeyCode::Char(' '));
        assert_eq!(draw(&mut list, 60, 15)[0], "> [ ] Caches");
        assert_eq!(list.selected(), "nothing selected yet");
    }

    #[test]
    fn what_takes_no_space_is_only_counted() {
        let mut list = TickList::new(vec![row("Setting", &[0])]);
        list.key(KeyCode::Char(' '));
        assert_eq!(list.selected(), "1 selected");
    }

    #[test]
    fn the_marked_row_stays_in_view() {
        let mut rows: Vec<Row> = (0..100).map(|n| row(&format!("Row {n}"), &[1])).collect();
        rows[0].heading = Some("Block".to_owned());
        rows[50].details = vec!["below".to_owned()];
        let mut list = TickList::new(rows);
        let marked = |list: &mut TickList| {
            let lines = draw(list, 60, 15);
            let line = lines.iter().find(|line| line.starts_with('>'));
            line.expect("the marked row is on the screen").clone()
        };

        assert_eq!(draw(&mut list, 60, 15)[0], "Block");
        for number in 1..100 {
            list.key(KeyCode::Down);
            assert_eq!(marked(&mut list), format!("> [ ] Row {number}"));
            if number == 50 {
                assert_eq!(draw(&mut list, 60, 15)[14], "      below");
            }
        }
        list.key(KeyCode::Down);
        assert_eq!(marked(&mut list), "> [ ] Row 99");
        list.key(KeyCode::Home);
        assert_eq!(draw(&mut list, 60, 15)[0], "Block");
        list.key(KeyCode::PageDown);
        assert_eq!(marked(&mut list), "> [ ] Row 13");
        list.key(KeyCode::PageUp);
        assert_eq!(marked(&mut list), "> [ ] Row 0");
        list.key(KeyCode::End);
        assert_eq!(marked(&mut list), "> [ ] Row 99");
    }

    #[test]
    fn columns_line_up_and_a_long_title_loses_its_middle() {
        let mut long = row(&format!(r"C:\{}\file.bin", "folder".repeat(20)), &[1]);
        long.right = "1 B".to_owned();
        long.tag = "ask";
        let mut short = row("a\nb", &[1]);
        short.right = "25.0 GB".to_owned();
        let mut list = TickList::new(vec![long, short]);

        let lines = draw(&mut list, 60, 15);

        assert_eq!(lines[0].len(), 60, "{}", lines[0]);
        assert!(lines[0].starts_with(r"> [ ] C:\folder"), "{}", lines[0]);
        assert!(
            lines[0].ends_with(r"\file.bin      1 B  ask"),
            "{}",
            lines[0]
        );
        assert!(lines[1].starts_with("  [ ] a b "), "{}", lines[1]);
        assert_eq!(lines[1].find("25.0 GB"), Some(48));
        assert_eq!(lines[2], "");
    }

    #[test]
    fn wide_letters_are_cut_by_their_columns() {
        assert_eq!(cut_middle("abcdefghij", 10), "abcdefghij");
        assert_eq!(cut_middle("abcdefghijk", 10), "abc...hijk");
        assert_eq!(
            cut_middle(&"\u{4e00}".repeat(8), 10),
            "\u{4e00}...\u{4e00}\u{4e00}"
        );
    }
}
