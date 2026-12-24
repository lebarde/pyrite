//! Callouts: a quote whose first line is `> [!type]`, optionally folded (`[!type]-`, open
//! `[!type]+`) and titled (`> [!tip] My title`), as Obsidian writes them. The quote's other
//! lines are its body. Each line is a `blockquote.callout` with the type's class
//! (`.callout-note`, `.callout-warning`…; the first line also `.callout-title`), so a theme
//! colours each type through `--callout-color`.

use std::ops::Range;

use pyrite_model::{BlockKind, Document, line};
use serde::Serialize;

/// A callout's type: the name written, the class it styles with, the title shown when none is
/// written. Aliases share their main type's class (Obsidian's list).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
pub struct CalloutType {
    /// The class it styles with (`callout-warning`), its aliases' too.
    pub class: &'static str,
    /// Its title when none is written.
    pub title: &'static str,
}

const fn t(class: &'static str, title: &'static str) -> CalloutType {
    CalloutType { class, title }
}

/// Every type and alias Pyrite knows (others style as `note` and show their name as written).
const TYPES: &[(&str, CalloutType)] = &[
    ("note", t("callout-note", "Note")),
    ("abstract", t("callout-abstract", "Abstract")),
    ("summary", t("callout-abstract", "Summary")),
    ("tldr", t("callout-abstract", "Tldr")),
    ("info", t("callout-info", "Info")),
    ("todo", t("callout-todo", "Todo")),
    ("tip", t("callout-tip", "Tip")),
    ("hint", t("callout-tip", "Hint")),
    ("important", t("callout-tip", "Important")),
    ("success", t("callout-success", "Success")),
    ("check", t("callout-success", "Check")),
    ("done", t("callout-success", "Done")),
    ("question", t("callout-question", "Question")),
    ("help", t("callout-question", "Help")),
    ("faq", t("callout-question", "Faq")),
    ("warning", t("callout-warning", "Warning")),
    ("caution", t("callout-warning", "Caution")),
    ("attention", t("callout-warning", "Attention")),
    ("failure", t("callout-failure", "Failure")),
    ("fail", t("callout-failure", "Fail")),
    ("missing", t("callout-failure", "Missing")),
    ("danger", t("callout-danger", "Danger")),
    ("error", t("callout-danger", "Error")),
    ("bug", t("callout-bug", "Bug")),
    ("example", t("callout-example", "Example")),
    ("quote", t("callout-quote", "Quote")),
    ("cite", t("callout-quote", "Cite")),
];

/// The classes of each type, for the style vocabulary.
pub const CLASSES: &[&str] = &[
    "callout",
    "callout-title",
    "callout-note",
    "callout-abstract",
    "callout-info",
    "callout-todo",
    "callout-tip",
    "callout-success",
    "callout-question",
    "callout-warning",
    "callout-failure",
    "callout-danger",
    "callout-bug",
    "callout-example",
    "callout-quote",
];

/// The type named `name` (any case); `None` for a name Pyrite doesn't know.
pub fn known(name: &str) -> Option<CalloutType> {
    TYPES.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, t)| *t)
}

/// What a callout's first line holds, as source ranges of the line.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Header {
    /// `[!type]` with its fold sign, if any.
    pub marker: Range<usize>,
    /// The type's name, inside the marker.
    pub name: Range<usize>,
    /// `Some('-')`: folded; `Some('+')`: foldable, open.
    pub fold: Option<char>,
    /// The title written after the marker (may be empty).
    pub title: Range<usize>,
}

/// The header of a quote line `> [!type]…`, if it is one. Type names are letters, digits, `-`
/// and `_`, as Obsidian accepts them.
pub fn header(text: &str) -> Option<Header> {
    let info = line::classify(text);
    if info.kind != BlockKind::Quote {
        return None;
    }
    let start = info.prefix_len;
    let rest = text.get(start..)?;
    let inner = rest.strip_prefix("[!")?;
    let close = inner.find(']')?;
    let name = inner.get(..close)?;
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let name_start = start.saturating_add(2);
    let name_end = name_start.saturating_add(name.len());
    let mut marker_end = name_end.saturating_add(1);
    let fold = match text.get(marker_end..).and_then(|r| r.chars().next()) {
        Some(c @ ('+' | '-')) => {
            marker_end = marker_end.saturating_add(1);
            Some(c)
        }
        _ => None,
    };
    let after = text.get(marker_end..).unwrap_or("");
    let title_start = marker_end.saturating_add(after.len() - after.trim_start().len());
    Some(Header { marker: start..marker_end, name: name_start..name_end, fold, title: title_start..text.len() })
}

/// One callout of a note: its lines (blocks) and its type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Callout {
    /// Its lines, the title's first.
    pub blocks: Range<usize>,
    /// Its type; styled as `note` when Pyrite doesn't know the name.
    pub kind: CalloutType,
    /// `Some('-')`: folded when rendered.
    pub fold: Option<char>,
}

/// Every callout of `doc`: a header line and the quote lines right after it (outside code
/// blocks).
pub fn callouts(doc: &Document) -> Vec<Callout> {
    let mut out = Vec::new();
    let mut i = 0usize;
    let n = doc.blocks.len();
    while i < n {
        let Some(h) = doc.block(i).filter(|b| b.kind == BlockKind::Quote).and_then(|b| header(&b.text)) else {
            i = i.saturating_add(1);
            continue;
        };
        let name = doc.block(i).and_then(|b| b.text.get(h.name.clone())).unwrap_or("");
        let kind = known(name).unwrap_or(t("callout-note", ""));
        let mut end = i.saturating_add(1);
        while doc.block(end).is_some_and(|b| b.kind == BlockKind::Quote && header(&b.text).is_none()) {
            end = end.saturating_add(1);
        }
        out.push(Callout { blocks: i..end, kind, fold: h.fold });
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_are_read_from_quote_lines() {
        let h = header("> [!Warning]- Mind the gap").unwrap();
        assert_eq!((h.marker, h.name, h.fold, h.title), (2..13, 4..11, Some('-'), 14..26));
        let h = header(">[!tip]").unwrap();
        assert_eq!((h.title.clone(), h.fold), (7..7, None));
        assert!(header("> [!] empty").is_none());
        assert!(header("> [!a b] spaced").is_none());
        assert!(header("[!note] not a quote").is_none());
        assert!(header("> [!note").is_none());
        assert!(header("> plain quote").is_none());
        assert!(header("> [!é]").is_some(), "any letter");
    }

    #[test]
    fn callouts_take_the_quote_lines_after_them() {
        let doc = Document::from_text(
            "> [!faq] Why?\n> Because.\n> More.\n\n> [!custom]\n> [!tip]\n> body\n> plain quote\ntext",
        )
        .unwrap();
        let c = callouts(&doc);
        assert_eq!(c.iter().map(|c| c.blocks.clone()).collect::<Vec<_>>(), vec![0..3, 4..5, 5..8]);
        assert_eq!(c.first().map(|c| c.kind), Some(t("callout-question", "Faq")));
        assert_eq!(c.get(1).map(|c| c.kind.class), Some("callout-note"), "unknown types look like notes");
    }
}
