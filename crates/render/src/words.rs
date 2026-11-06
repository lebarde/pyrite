//! The words of a line that a spell checker should read: its prose, without what Markdown
//! gives another meaning to (code, math, links, tags, footnotes, comments, a callout's type).

use std::ops::Range;

use crate::inline::{self, Kind};

/// A word this short is an initial or a typo-proof letter.
const MIN_CHARS: usize = 2;

/// What is no prose, by its kind.
fn opaque(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Code | Kind::Math | Kind::Comment | Kind::Tag | Kind::Footnote | Kind::Url | Kind::Escape | Kind::Marker
    )
}

/// Whether an apostrophe or a hyphen at `at`, between letters, joins them in one word.
fn joins(c: char, before: Option<char>, after: Option<char>) -> bool {
    matches!(c, '\'' | '’' | '-') && before.is_some_and(char::is_alphabetic) && after.is_some_and(char::is_alphabetic)
}

/// The words of `text` from `start` on (a line's content, past its Markdown prefix), as byte
/// ranges. A word touching a digit (`h2o`, `3D`) isn't one.
pub fn words(text: &str, start: usize) -> Vec<Range<usize>> {
    let start = start.min(text.len());
    if text.len() > inline::MAX_INLINE_BYTES || !text.is_char_boundary(start) {
        return Vec::new();
    }
    let found = inline::parse(text, start..text.len());
    let mut hidden: Vec<Range<usize>> =
        found.marks.iter().filter(|m| opaque(m.kind)).map(|m| m.range.clone()).collect();
    hidden.extend(found.links.iter().map(|l| l.range.clone()));
    if let Some(end) = text.get(start..).filter(|t| t.starts_with("[!")).and_then(|t| t.find(']')) {
        hidden.push(start..start.saturating_add(end));
    }
    let shown = |r: &Range<usize>| !hidden.iter().any(|h| h.start < r.end && r.start < h.end);
    tokens(text, start).into_iter().filter(shown).collect()
}

/// Every run of letters from `start` on, apostrophes and hyphens inside it included.
fn tokens(text: &str, start: usize) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut chars = text.get(start..).unwrap_or("").char_indices().peekable();
    let mut before = text.get(..start).and_then(|t| t.chars().next_back());
    let mut word: Option<(usize, usize, bool)> = None; // (start, characters, a digit touches it)
    while let Some((i, c)) = chars.next() {
        let at = start.saturating_add(i);
        let after = chars.peek().map(|&(_, c)| c);
        let letter = c.is_alphabetic();
        if letter || (word.is_some() && joins(c, before, after)) {
            let (from, count, digit) = word.unwrap_or((at, 0, before.is_some_and(char::is_numeric)));
            word = Some((from, count.saturating_add(1), digit));
        } else if let Some((from, count, digit)) = word.take()
            && count >= MIN_CHARS
            && !digit
            && !c.is_numeric()
        {
            out.push(from..at);
        }
        before = Some(c);
    }
    if let Some((from, count, digit)) = word
        && count >= MIN_CHARS
        && !digit
    {
        out.push(from..text.len());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(text: &str) -> Vec<&str> {
        words(text, 0).into_iter().map(|r| text.get(r).unwrap_or("")).collect()
    }

    #[test]
    fn prose_is_split_in_words() {
        assert_eq!(list("L'été, c'est porte-monnaie !"), vec!["L'été", "c'est", "porte-monnaie"]);
        assert_eq!(list("aujourd’hui a b"), vec!["aujourd’hui"]);
        assert_eq!(list("fin- -debut"), vec!["fin", "debut"]);
        assert_eq!(list("h2o 3D ok"), vec!["ok"]);
    }

    #[test]
    fn what_isnt_prose_is_left_out() {
        assert_eq!(list("vrai `kode` $x^2$ #tagg fin"), vec!["vrai", "fin"]);
        assert_eq!(list("voir [[Nom Faux|alias]] et [texte](http://a.b) fin"), vec!["voir", "et", "fin"]);
        assert_eq!(list("va sur https://exemple.org/page fin"), vec!["va", "sur", "fin"]);
        assert_eq!(list("**gras** *mot* ==haut=="), vec!["gras", "mot", "haut"]);
        assert_eq!(list("mot[^note] %%cache%% fin"), vec!["mot", "fin"]);
        assert_eq!(list("[!note] Titre"), vec!["Titre"]);
    }

    #[test]
    fn hostile_lines_never_panic() {
        assert!(words("é", 1).is_empty());
        assert!(words("abc", 99).is_empty());
        assert_eq!(words(&"a".repeat(inline::MAX_INLINE_BYTES + 1), 0), Vec::<Range<usize>>::new());
    }
}
