//! Fuzzy matching for the command palette, the Quick Switcher and the link suggestions: the
//! query's characters must appear in order (case and Latin letters' accents ignored); runs of
//! consecutive characters, word starts and an early first match score higher. Original scoring,
//! linear in the candidate's length.

/// Longest query scored (the rest is ignored).
pub const MAX_QUERY: usize = 128;

/// A match: higher `score` is better; `chars` are the matched characters' indices (in
/// `char`s) of the candidate, for highlighting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Match {
    /// How good it is.
    pub score: i32,
    /// What to highlight.
    pub chars: Vec<usize>,
}

/// The letter `c` is compared as: in lowercase, and without its accent when it is a Latin one
/// (`É`, `e`). Only those: a Korean syllable decomposes too, into its own letters.
fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut base = None;
    unicode_normalization::char::decompose_canonical(c, |d| {
        base.get_or_insert(d);
    });
    match base {
        Some(letter) if letter.is_ascii_alphabetic() => letter.to_ascii_lowercase(),
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

/// How a name sorts as a reader expects: its letters folded as the fuzzy match folds them (case and Latin
/// accents ignored), so that « Été » comes with the E's, not after « Zebra » as its bytes would
/// put it. Names equal so compare next by their own text.
pub fn sort_key(name: &str) -> String {
    name.chars().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).map(fold).collect()
}

fn is_word_start(prev: Option<char>, c: char) -> bool {
    match prev {
        None => true,
        Some(p) => !p.is_alphanumeric() || (p.is_lowercase() && c.is_uppercase()),
    }
}

/// A query prepared once for many candidates (the Quick Switcher scores every note of the
/// vault per keystroke): its characters folded, whitespace dropped.
#[derive(Clone, Debug)]
pub struct Query(Vec<char>);

impl Query {
    /// Get a query ready, once for all the candidates: case and accents set aside, blanks ignored.
    pub fn new(query: &str) -> Query {
        // (An accent typed apart from its letter isn't one to find.)
        let told = |c: &char| !c.is_whitespace() && !unicode_normalization::char::is_combining_mark(*c);
        Query(query.chars().filter(told).take(MAX_QUERY).map(fold).collect())
    }

    /// How well `text` matches, or `None` when it doesn't. An empty query matches everything
    /// with score 0.
    pub fn score(&self, text: &str) -> Option<Match> {
        let q = &self.0;
        if q.is_empty() {
            return Some(Match { score: 0, chars: Vec::new() });
        }
        let mut chars = Vec::with_capacity(q.len());
        let mut score = 0i32;
        let mut qi = 0usize;
        let mut prev: Option<char> = None;
        let mut last_hit: Option<usize> = None;
        let mut len = 0usize;
        for (i, c) in text.chars().enumerate() {
            len = i + 1;
            let Some(&want) = q.get(qi) else { continue };
            if fold(c) == want {
                let mut s = 1;
                if last_hit.is_some_and(|l| l.saturating_add(1) == i) {
                    s += 5;
                }
                if is_word_start(prev, c) {
                    s += 4;
                }
                if i == 0 {
                    s += 3;
                }
                score = score.saturating_add(s);
                chars.push(i);
                last_hit = Some(i);
                qi += 1;
            }
            prev = Some(c);
        }
        if qi < q.len() {
            return None;
        }
        // Shorter candidates and earlier first matches win ties.
        let first = chars.first().copied().unwrap_or(0);
        score = score.saturating_sub(i32::try_from(first.min(50)).unwrap_or(50));
        score = score.saturating_sub(i32::try_from(len.min(400) / 8).unwrap_or(50));
        Some(Match { score, chars })
    }

    /// The best of [`Query::score`] against a name and against a longer text (a path): the
    /// name counts more.
    pub fn score_named(&self, name: &str, full: &str) -> Option<i32> {
        let a = self.score(name).map(|m| m.score.saturating_add(20));
        let b = self.score(full).map(|m| m.score);
        a.max(b)
    }
}

/// How well `text` matches `query` (see [`Query::score`]; prepare a [`Query`] to score many
/// candidates).
pub fn score(query: &str, text: &str) -> Option<Match> {
    Query::new(query).score(text)
}

/// See [`Query::score_named`].
pub fn score_named(query: &str, name: &str, full: &str) -> Option<i32> {
    Query::new(query).score_named(name, full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_dont_matter() {
        for (q, text) in [
            ("modele", "Choisir le modèle"),
            ("modèle", "Choisir le modele"),
            ("ETE", "Été"),
            ("ete", "e\u{301}te\u{301}"),
            ("e\u{301}te", "été"),
        ] {
            assert!(score(q, text).is_some(), "{q} in {text}");
        }
        assert_eq!(score("한", "하"), None, "a Korean syllable is a letter of its own");
    }

    #[test]
    fn letters_in_order_match_and_better_matches_score_higher() {
        assert!(score("qs", "Quick Switcher").is_some());
        assert!(score("sq", "Quick Switcher").is_none());
        assert_eq!(score("", "x").map(|m| m.score), Some(0));
        let word = score("ow", "Open Workspace").unwrap().score;
        let inside = score("ow", "Slowly").unwrap().score;
        assert!(word > inside, "{word} {inside}");
        let run = score("open", "Open Note").unwrap().score;
        let spread = score("open", "Other Page Entries Now").unwrap().score;
        assert!(run > spread);
        assert_eq!(score("ON", "open note").unwrap().chars, vec![0, 3]);
        // Hostile input never panics.
        let long = "a".repeat(10_000);
        let _ = score(&long, &long);
        let _ = score("é", "Été");
        assert!(score_named("mtg", "Meeting", "work/Meeting.md").is_some());
    }
}
