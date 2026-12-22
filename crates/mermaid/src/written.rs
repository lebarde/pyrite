//! A diagram's lines as its reader takes them.

/// The lines after the first written one (the diagram's kind, `classDiagram`), each with its
/// number, without the `;` that may end it.
pub(crate) fn statements(lines: &[(usize, String)]) -> impl Iterator<Item = (usize, &str)> {
    let written = lines.iter().map(|(n, text)| (*n, text.trim())).filter(|(_, text)| !text.is_empty());
    written.skip(1).map(|(n, text)| (n, text.trim_end_matches(';').trim()))
}

/// The number of the last line: where what never closes is said to be missing.
pub(crate) fn last(lines: &[(usize, String)]) -> usize {
    lines.last().map_or(1, |(n, _)| *n)
}
