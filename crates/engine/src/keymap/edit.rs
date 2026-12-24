//! What operators do to a span of the note: take its text, delete it, change its case, join
//! lines, put text back. Shared by the keymaps; each returns where the caret goes after it.
//! Indenting is the editor's own commands (`edit.indent`, `edit.unindent`), which renumber
//! lists as they go.

use pyrite_model::{Document, Pos, Result};

use super::Span;
use super::motion::{first_non_blank, last_char, line, line_len};
use super::registers::Register;

/// Line `b`'s end.
fn end_of(doc: &Document, b: usize) -> Pos {
    Pos::new(b, line_len(doc, b))
}

/// The text of `span`, as a register keeps it.
pub fn text_of(doc: &Document, span: Span) -> Result<Register> {
    if span.lines {
        let text = doc.text_range(Pos::new(span.start.block, 0), end_of(doc, span.end.block))?;
        Ok(Register { text, lines: true, block: false })
    } else {
        Ok(Register { text: doc.text_range(span.start, span.end)?, lines: false, block: false })
    }
}

/// Delete `span`. Whole lines take their line break with them (the one before when they are
/// the note's last); the caret goes to the first character that is not blank of the line
/// after them. Characters leave the caret where they started.
pub fn delete(doc: &mut Document, span: Span) -> Result<Pos> {
    if !span.lines {
        return doc.delete_range(span.start, span.end);
    }
    let (first, last) = (span.start.block, span.end.block.min(doc.blocks.len().saturating_sub(1)));
    let count = doc.blocks.len();
    let landing = if last + 1 < count {
        doc.delete_range(Pos::new(first, 0), Pos::new(last + 1, 0))?;
        first
    } else if first > 0 {
        doc.delete_range(end_of(doc, first - 1), end_of(doc, last))?;
        first - 1
    } else {
        doc.delete_range(Pos::new(0, 0), end_of(doc, last))?;
        0
    };
    doc.ensure_nonempty();
    Ok(first_non_blank(doc, landing))
}

/// `cc`, `S`: the lines' text goes, the first one's indent stays; the caret after the indent,
/// to type.
pub fn clear_lines(doc: &mut Document, span: Span) -> Result<Pos> {
    let (first, last) = (span.start.block, span.end.block.min(doc.blocks.len().saturating_sub(1)));
    let text = line(doc, first);
    let indent = text.len() - text.trim_start().len();
    let from = Pos::new(first, indent.min(text.len()));
    doc.delete_range(from, end_of(doc, last))?;
    Ok(from)
}

/// Which way an operator changes case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// `gu`
    Lower,
    /// `gU`
    Upper,
    /// `g~`
    Toggle,
}

/// `text` in another case.
pub fn cased(text: &str, case: Case) -> String {
    match case {
        Case::Lower => text.to_lowercase(),
        Case::Upper => text.to_uppercase(),
        Case::Toggle => text
            .chars()
            .flat_map(|c| -> Box<dyn Iterator<Item = char>> {
                if c.is_lowercase() { Box::new(c.to_uppercase()) } else { Box::new(c.to_lowercase()) }
            })
            .collect(),
    }
}

/// Change the case of `span`'s text; the caret goes to its start.
pub fn change_case(doc: &mut Document, span: Span, case: Case) -> Result<Pos> {
    let (a, b) =
        if span.lines { (Pos::new(span.start.block, 0), end_of(doc, span.end.block)) } else { (span.start, span.end) };
    let text = doc.text_range(a, b)?;
    let new = cased(&text, case);
    if new != text {
        doc.delete_range(a, b)?;
        doc.insert_text(a, &new)?;
    }
    Ok(a)
}

/// `J`: `count` lines from `first` become one (at least two): each next line's leading blanks
/// go, a space joins them unless the line was empty or starts with `)`. The caret on the last
/// joint.
pub fn join(doc: &mut Document, first: usize, count: usize) -> Result<Pos> {
    let joins = count.max(2) - 1;
    let mut at = Pos::new(first, last_char(doc, first));
    for _ in 0..joins {
        if first + 1 >= doc.blocks.len() {
            break;
        }
        let next = line(doc, first + 1);
        let blanks = next.len() - next.trim_start().len();
        let joint = end_of(doc, first);
        let here = line(doc, first);
        let space = !here.is_empty()
            && !here.ends_with(' ')
            && !next.trim_start().is_empty()
            && !next.trim_start().starts_with(')');
        doc.delete_range(joint, Pos::new(first + 1, blanks))?;
        if space {
            doc.insert_text(joint, " ")?;
        }
        at = joint;
    }
    Ok(at)
}

/// Put `reg` back `count` times: after the caret (`after`) or before it, by characters, or as
/// lines below or above the caret's line. The caret on the last character put, or on the first
/// line put.
pub fn put(doc: &mut Document, caret: Pos, reg: &Register, after: bool, count: usize) -> Result<Pos> {
    let count = count.max(1);
    // Checked before the text is made: `9999p` of a big register would ask for gigabytes.
    if reg.text.len().saturating_add(1).saturating_mul(count) > pyrite_model::MAX_DOC_BYTES {
        return Err(pyrite_model::ModelError::TooLarge(pyrite_model::MAX_DOC_BYTES));
    }
    if reg.lines {
        let block: Vec<&str> = std::iter::repeat_n(reg.text.as_str(), count).collect();
        let text = block.join("\n");
        let first = if after {
            doc.insert_text(end_of(doc, caret.block), &format!("\n{text}"))?;
            caret.block + 1
        } else {
            doc.insert_text(Pos::new(caret.block, 0), &format!("{text}\n"))?;
            caret.block
        };
        return Ok(first_non_blank(doc, first));
    }
    let text = reg.text.repeat(count);
    let at = if after && line_len(doc, caret.block) > 0 { super::motion::after_char(doc, caret) } else { caret };
    let end = doc.insert_text(at, &text)?;
    // On the last character put.
    Ok(doc.prev(end).filter(|p| *p >= at).unwrap_or(at))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(t: &str) -> Document {
        Document::from_text(t).unwrap()
    }

    fn lines(a: usize, b: usize) -> Span {
        Span { start: Pos::new(a, 0), end: Pos::new(b, 0), lines: true }
    }

    #[test]
    fn whole_lines_go_with_their_break() {
        let mut d = doc("a\n  b\nc");
        assert_eq!(delete(&mut d, lines(0, 0)).unwrap(), Pos::new(0, 2));
        assert_eq!(d.plain_text(), "  b\nc");
        assert_eq!(delete(&mut d, lines(1, 1)).unwrap(), Pos::new(0, 2), "the last line: the break before");
        assert_eq!(d.plain_text(), "  b");
        assert_eq!(delete(&mut d, lines(0, 0)).unwrap(), Pos::new(0, 0));
        assert_eq!(d.plain_text(), "");
        let mut d = doc("  one\ntwo\nthree");
        assert_eq!(clear_lines(&mut d, lines(0, 1)).unwrap(), Pos::new(0, 2));
        assert_eq!(d.plain_text(), "  \nthree");
    }

    #[test]
    fn case_join_and_put() {
        let mut d = doc("Hello World");
        let span = Span { start: Pos::new(0, 0), end: Pos::new(0, 5), lines: false };
        change_case(&mut d, span, Case::Toggle).unwrap();
        assert_eq!(d.plain_text(), "hELLO World");
        let mut d = doc("a\n   b\n\n)c");
        assert_eq!(join(&mut d, 0, 2).unwrap(), Pos::new(0, 1));
        assert_eq!(d.plain_text(), "a b\n\n)c");
        join(&mut d, 0, 3).unwrap();
        assert_eq!(d.plain_text(), "a b)c", "no space for an empty line nor before )");
        let mut d = doc("ab\ncd");
        let chars = Register { text: "XY".into(), lines: false, block: false };
        assert_eq!(put(&mut d, Pos::new(0, 0), &chars, true, 2).unwrap(), Pos::new(0, 4));
        assert_eq!(d.plain_text(), "aXYXYb\ncd");
        let line = Register { text: "new".into(), lines: true, block: false };
        assert_eq!(put(&mut d, Pos::new(1, 1), &line, true, 1).unwrap(), Pos::new(2, 0));
        assert_eq!(put(&mut d, Pos::new(0, 3), &line, false, 1).unwrap(), Pos::new(0, 0));
        assert_eq!(d.plain_text(), "new\naXYXYb\ncd\nnew");
        let mut d = doc("");
        assert_eq!(put(&mut d, Pos::new(0, 0), &chars, true, 1).unwrap(), Pos::new(0, 1));
        assert_eq!(d.plain_text(), "XY");
    }
}
