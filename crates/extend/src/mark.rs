//! How a module dresses a line of a note: which of its bytes to show in what way. The line's text
//! never changes, and a mark names a role the theme knows, not a colour.

use std::ops::Range;

use serde::{Deserialize, Serialize};

/// A piece of a line, dressed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mark {
    /// Its bytes in the line.
    pub range: Range<usize>,
    /// What it is.
    pub kind: MarkKind,
    /// The piece it is a part of, for syntax: Live Preview shows it while the caret touches any of
    /// that piece (`[`, `::` and `]` with the whole field).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<Range<usize>>,
    /// The text to show in its place, for [`MarkKind::Said`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

impl Mark {
    /// `range` is a `kind`.
    pub fn new(range: Range<usize>, kind: MarkKind) -> Mark {
        Mark { range, kind, of: None, text: None }
    }

    /// `range` is syntax of the piece `of`.
    pub fn syntax(range: Range<usize>, of: Range<usize>) -> Mark {
        Mark { range, kind: MarkKind::Syntax, of: Some(of), text: None }
    }
}

impl Mark {
    /// `text` in the place of `range`, a code span and its backticks: its source shows while the
    /// caret touches it.
    pub fn said(range: Range<usize>, text: String) -> Mark {
        Mark { of: Some(range.clone()), range, kind: MarkKind::Said, text: Some(text) }
    }
}

/// What a piece of a line is: a class of the style tree's `span`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MarkKind {
    /// Syntax: hidden where the note's own syntax is (Live Preview away from the caret, Reading
    /// view).
    Syntax,
    /// Code that asks something: its answer shows instead ([`Mark::said`]).
    Said,
    /// The name of a field (`span.field-key`).
    Key,
    /// A field's value (`span.field-value`).
    Value,
    /// A date to come (`span.date`).
    Date,
    /// A date gone by, of something not done (`span.date.overdue`).
    Overdue,
    /// Something said in passing: a done date, a recurrence (`span.detail`).
    Detail,
}
