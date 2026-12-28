//! Aligned blocks: a heading with its total and one line for each target below it.

use super::output::human_bytes;
use super::style::Paint;

pub struct Block {
    pub title: &'static str,
    pub bytes: u64,
    pub rows: Vec<Row>,
}

pub struct Row {
    pub label: String,
    pub bytes: u64,
    pub note: String,
    /// Lines shown under the row, such as paths.
    pub details: Vec<String>,
}

/// The blocks with a blank line between them, sizes in two columns across all of them.
pub fn blocks(blocks: &[Block], paint: Paint) -> String {
    let rows = || blocks.iter().flat_map(|block| &block.rows);
    let label = rows().map(|row| row.label.len()).max().unwrap_or(0);
    let label = label.max(blocks.iter().map(|b| b.title.len()).max().unwrap_or(0));
    let size = rows()
        .map(|row| human_bytes(row.bytes).len())
        .chain(blocks.iter().map(|b| human_bytes(b.bytes).len()))
        .max()
        .unwrap_or(0);
    let texts: Vec<String> = blocks
        .iter()
        .map(|block| {
            let heading = format!(
                "{:<width$}{:>size$}",
                block.title,
                human_bytes(block.bytes),
                width = label + 12
            );
            let mut text = format!("{}\n", paint.heading(&heading));
            for row in &block.rows {
                let line = format!(
                    "  {:<label$}  {:>size$}   {}",
                    row.label,
                    human_bytes(row.bytes),
                    row.note
                );
                text.push_str(line.trim_end());
                text.push('\n');
                for detail in &row.details {
                    text.push_str(&format!("      {detail}\n"));
                }
            }
            text
        })
        .collect();
    texts.join("\n")
}
