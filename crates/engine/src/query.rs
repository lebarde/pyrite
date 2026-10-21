//! The search language of the search pane (`search.global`): words that must all appear
//! (anywhere in the note), `"exact phrases"`, `-excluded` words, and operators
//! `path:`, `file:`, `tag:` (also `tag:#x`; `tag:a` also finds `#a/b`), `line:(…)` is not
//! supported yet. Case is ignored unless asked. Original syntax inspired by common search
//! conventions.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

/// Most terms in a query.
pub const MAX_TERMS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Field {
    /// The note's text.
    Content,
    /// Its vault path.
    Path,
    /// Its file name.
    File,
    /// One of its tags.
    Tag,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Term {
    pub field: Field,
    pub text: String,
    pub negated: bool,
}

/// A parsed query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub terms: Vec<Term>,
    pub case_sensitive: bool,
}

/// What a note offers to a query.
pub struct Candidate<'a> {
    pub path: &'a str,
    pub name: &'a str,
    pub text: &'a str,
    pub tags: &'a [String],
}

impl Query {
    pub fn parse(q: &str, case_sensitive: bool) -> Query {
        let mut terms = Vec::new();
        let mut rest = q.trim();
        while !rest.is_empty() && terms.len() < MAX_TERMS {
            let negated = rest.starts_with('-') && rest.len() > 1;
            if negated {
                rest = rest.get(1..).unwrap_or("");
            }
            let (field, after) = [("path:", Field::Path), ("file:", Field::File), ("tag:", Field::Tag)]
                .into_iter()
                .find_map(|(p, f)| rest.strip_prefix(p).map(|r| (f, r)))
                .unwrap_or((Field::Content, rest));
            let (word, next) = if let Some(quoted) = after.strip_prefix('"') {
                match quoted.find('"') {
                    Some(end) => (quoted.get(..end).unwrap_or(""), quoted.get(end.saturating_add(1)..).unwrap_or("")),
                    None => (quoted, ""),
                }
            } else {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (after.get(..end).unwrap_or(""), after.get(end..).unwrap_or(""))
            };
            let mut text = word.to_string();
            if field == Field::Tag {
                text = text.trim_start_matches('#').to_string();
            }
            if !case_sensitive {
                text = text.to_lowercase();
            }
            if !text.is_empty() {
                terms.push(Term { field, text, negated });
            }
            rest = next.trim_start();
        }
        Query { terms, case_sensitive }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.iter().all(|t| t.negated)
    }

    fn norm(&self, s: &str) -> String {
        if self.case_sensitive { s.to_string() } else { s.to_lowercase() }
    }

    fn has(&self, t: &Term, c: &Candidate, text_norm: &str) -> bool {
        match t.field {
            Field::Content => text_norm.contains(&t.text),
            Field::Path => self.norm(c.path).contains(&t.text),
            Field::File => self.norm(c.name).contains(&t.text),
            Field::Tag => c.tags.iter().any(|tag| {
                let tag = self.norm(tag);
                tag == t.text || tag.starts_with(&format!("{}/", t.text))
            }),
        }
    }

    /// Whether a note matches: every term there, every negated term absent.
    pub fn matches(&self, c: &Candidate) -> bool {
        if self.is_empty() {
            return false;
        }
        let text = self.norm(c.text);
        self.terms.iter().all(|t| self.has(t, c, &text) != t.negated)
    }

    /// The byte ranges of `line` the content terms hit (for highlighting), sorted.
    pub fn hits(&self, line: &str) -> Vec<(usize, usize)> {
        let hay = self.norm(line);
        // Lowercasing can change byte lengths: only highlight when it didn't.
        if hay.len() != line.len() {
            return if self.terms.iter().any(|t| !t.negated && t.field == Field::Content && hay.contains(&t.text)) {
                vec![(0, 0)]
            } else {
                Vec::new()
            };
        }
        let mut out = Vec::new();
        for t in self.terms.iter().filter(|t| !t.negated && t.field == Field::Content) {
            for (i, m) in hay.match_indices(t.text.as_str()) {
                out.push((i, i.saturating_add(m.len())));
                if out.len() > 64 {
                    break;
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// Whether the query has words to look for in the text (else every match is the note).
    pub fn has_content_terms(&self) -> bool {
        self.terms.iter().any(|t| !t.negated && t.field == Field::Content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_combine_words_phrases_operators_and_exclusions() {
        let q = Query::parse(r#"plan "next week" -draft path:work tag:#project"#, false);
        assert_eq!(q.terms.len(), 5);
        let tags = vec!["project/alpha".to_string()];
        let c = Candidate { path: "work/Plan.md", name: "Plan", text: "The PLAN for next week.", tags: &tags };
        assert!(q.matches(&c));
        let draft = Candidate { text: "plan for next week, draft", ..c };
        assert!(!q.matches(&draft));
        assert_eq!(Query::parse("plan", false).hits("A plan, a Plan"), vec![(2, 6), (10, 14)]);
        assert!(!Query::parse("-x", false).matches(&c), "only exclusions match nothing");
        assert!(Query::parse("", false).is_empty());
        let _ = Query::parse(r#"" "tag: -  path:"#, true);
        let _ = Query::parse("İ", false).hits("İstanbul");
    }
}
