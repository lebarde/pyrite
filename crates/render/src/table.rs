//! GFM tables: which lines of a document form a table, and the cells of a row.
//!
//! A table is a header row, a delimiter row (`| --- | :-: |`, as many cells as the header)
//! and the rows after it that contain a `|`, up to a blank line or a line of another kind.
//! Each line stays its own block: a painter aligns the cells of a table's rows itself.

use std::ops::Range;

use pyrite_model::{BlockKind, Document};
use serde::Serialize;

/// Most columns a table may have (wider rows are cut there).
pub const MAX_COLUMNS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Header,
    Delimiter,
    Body,
}

/// One table of a document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Table {
    /// Its blocks: the header is the first, the delimiter the second.
    pub blocks: Range<usize>,
    pub aligns: Vec<Align>,
}

impl Table {
    pub fn role(&self, block: usize) -> Option<Role> {
        if !self.blocks.contains(&block) {
            return None;
        }
        Some(match block.saturating_sub(self.blocks.start) {
            0 => Role::Header,
            1 => Role::Delimiter,
            _ => Role::Body,
        })
    }
}

/// The cells of a row: source ranges of their content, trimmed, without the pipes. A `|`
/// escaped as `\|` or inside a code span doesn't split.
pub fn cells(text: &str) -> Vec<Range<usize>> {
    let mut pipes = Vec::new();
    let mut code: Option<usize> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                let _ = chars.next();
            }
            '`' => {
                let mut n = 1usize;
                while chars.peek().is_some_and(|(_, c)| *c == '`') {
                    let _ = chars.next();
                    n = n.saturating_add(1);
                }
                code = match code {
                    None => Some(n),
                    Some(open) if open == n => None,
                    other => other,
                };
            }
            '|' if code.is_none() => pipes.push(i),
            _ => {}
        }
    }
    let trimmed_start = text.len().saturating_sub(text.trim_start().len());
    let trimmed_end = text.trim_end().len();
    let mut bounds: Vec<usize> = Vec::with_capacity(pipes.len().saturating_add(2));
    // A leading or trailing pipe is a border, not an empty cell.
    if pipes.first() != Some(&trimmed_start) {
        bounds.push(trimmed_start);
    }
    for p in &pipes {
        bounds.push(*p);
    }
    let ends_with_pipe = trimmed_end > 0 && pipes.last() == Some(&trimmed_end.saturating_sub(1));
    if !ends_with_pipe {
        bounds.push(trimmed_end);
    }
    let mut out = Vec::new();
    for w in bounds.windows(2) {
        let (Some(&a), Some(&b)) = (w.first(), w.get(1)) else { continue };
        // Skip the pipe at `a` (when it is one).
        let start = if text.get(a..a.saturating_add(1)) == Some("|") { a.saturating_add(1) } else { a };
        let cell = text.get(start..b).unwrap_or("");
        let lead = cell.len().saturating_sub(cell.trim_start().len());
        let s = start.saturating_add(lead);
        let e = start.saturating_add(cell.trim_end().len()).max(s);
        out.push(s..e);
        if out.len() >= MAX_COLUMNS {
            break;
        }
    }
    out
}

/// The alignments of a delimiter row, or `None` if it isn't one.
fn delimiter(text: &str) -> Option<Vec<Align>> {
    if !text.contains('-') {
        return None;
    }
    let cs = cells(text);
    if cs.is_empty() {
        return None;
    }
    cs.iter()
        .map(|r| {
            let c = text.get(r.clone())?;
            let left = c.starts_with(':');
            let right = c.ends_with(':') && c.len() > 1;
            let dashes = c.trim_matches(':');
            if dashes.is_empty() || !dashes.bytes().all(|b| b == b'-') {
                return None;
            }
            Some(match (left, right) {
                (true, true) => Align::Center,
                (false, true) => Align::Right,
                _ => Align::Left,
            })
        })
        .collect()
}

fn is_row(doc: &Document, i: usize) -> bool {
    doc.block(i).is_some_and(|b| b.kind == BlockKind::Normal && b.text.contains('|') && !b.text.trim().is_empty())
}

/// Every table of the document, in order.
pub fn tables(doc: &Document) -> Vec<Table> {
    let mut out = Vec::new();
    let n = doc.blocks.len();
    let mut i = 0usize;
    while i.saturating_add(1) < n {
        let header = doc.block(i).map(|b| b.text.as_str()).unwrap_or("");
        let next = i.saturating_add(1);
        let aligns = if is_row(doc, i) && doc.block(next).is_some_and(|b| b.kind == BlockKind::Normal) {
            doc.block(next).and_then(|b| delimiter(&b.text)).filter(|a| a.len() == cells(header).len())
        } else {
            None
        };
        let Some(aligns) = aligns else {
            i = next;
            continue;
        };
        let mut end = next.saturating_add(1);
        while end < n && is_row(doc, end) {
            end = end.saturating_add(1);
        }
        out.push(Table { blocks: i..end, aligns });
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn texts<'a>(t: &'a str, cs: &[Range<usize>]) -> Vec<&'a str> {
        cs.iter().filter_map(|r| t.get(r.clone())).collect()
    }

    #[test]
    fn cells_split_on_unescaped_pipes() {
        let t = "| a | `x|y` | c\\|d |";
        assert_eq!(texts(t, &cells(t)), vec!["a", "`x|y`", "c\\|d"]);
        let t = "a | b";
        assert_eq!(texts(t, &cells(t)), vec!["a", "b"]);
        let t = "| a || b |";
        assert_eq!(texts(t, &cells(t)), vec!["a", "", "b"]);
    }

    #[test]
    fn tables_are_found_with_their_alignments() {
        let d =
            Document::from_text("intro\n| A | B | C |\n|:--|:-:|--:|\n| 1 | 2 | 3 |\nx | y | z\n\nafter | not a table")
                .unwrap_or_default();
        let t = tables(&d);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].blocks, 1..5);
        assert_eq!(t[0].aligns, vec![Align::Left, Align::Center, Align::Right]);
        assert_eq!(t[0].role(2), Some(Role::Delimiter));
        assert_eq!(t[0].role(4), Some(Role::Body));
        // A delimiter with a different number of cells is no table.
        let d = Document::from_text("| a | b |\n| --- |").unwrap_or_default();
        assert!(tables(&d).is_empty());
        // Inside a code fence, nothing is a table.
        let d = Document::from_text("```\n| a |\n| - |\n```").unwrap_or_default();
        assert!(tables(&d).is_empty());
    }

    proptest! {
        #[test]
        fn hostile_rows_never_panic(t in "[ |`\\\\a:é-]{0,30}") {
            for r in cells(&t) {
                prop_assert!(r.start <= r.end && r.end <= t.len());
                prop_assert!(t.is_char_boundary(r.start) && t.is_char_boundary(r.end));
            }
            let _ = delimiter(&t);
        }
    }
}
