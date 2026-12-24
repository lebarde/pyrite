//! What a note's text holds that the link index doesn't keep: its fields (`key:: value`), its list
//! items and tasks, its headings. Read once per version of a note, away from the window's thread
//! when the vault is large, and only when a module that needs it is on.

use std::ops::Range;

use pyrite_model::{BlockKind, line};

/// Most list items read in a note: a note is at most a million lines, a person's a few hundred.
const MAX_ITEMS: usize = 20_000;
/// Most fields read in a line.
const MAX_FIELDS: usize = 64;

/// What was read in a note's text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    /// Its fields, in the order written: names and values as written. A list item's are its own
    /// ([`Item::fields`]), not the note's: a task that is urgent doesn't make the others so.
    pub fields: Vec<(String, String)>,
    /// Its list items, tasks among them, from the top.
    pub items: Vec<Item>,
}

/// A list item.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    /// Its line in the file, from 0 (the properties' lines count).
    pub line: usize,
    /// How many lines it takes, those it goes on to included.
    pub lines: usize,
    /// The item it is nested in: its place in [`Read::items`].
    pub parent: Option<usize>,
    /// What is between its brackets, for a task: ` `, `x`, `/`…
    pub status: Option<char>,
    /// Its text, without its bullet nor its box.
    pub text: String,
    /// The heading it is under.
    pub heading: Option<String>,
    /// Its fields.
    pub fields: Vec<(String, String)>,
    /// Its block's id (`^id` at its end).
    pub block_id: Option<String>,
}

/// A field written in a line, by the places of its parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldSpan {
    /// All of it, its brackets included.
    pub whole: Range<usize>,
    /// Its name.
    pub key: Range<usize>,
    /// Its value, without the spaces around it.
    pub value: Range<usize>,
    /// What encloses it: `[`, `(`, or nothing for a field that is its line.
    pub open: Option<char>,
}

/// The code spans of a line (`` `…` ``): what is in them is no field.
pub fn code_spans(line: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    let mut at = 0usize;
    while let Some(found) = line.get(at..).and_then(|r| r.find('`')) {
        let start = at + found;
        let ticks = line.get(start..).map_or(1, |r| r.bytes().take_while(|b| *b == b'`').count()).max(1);
        at = start + ticks;
        match open {
            Some((from, n)) if n == ticks => {
                out.push(from..at);
                open = None;
            }
            Some(_) => {}
            None => open = Some((start, ticks)),
        }
    }
    out
}

/// Whether `text` can be the name of a field that is its line: words, perhaps in bold. (Between
/// brackets a name may be anything, an emoji too.)
fn is_line_key(text: &str) -> bool {
    let bare = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '/' | '*' | '~' | '&' | '\'' | '’');
    text.chars().any(char::is_alphanumeric) && text.chars().all(bare)
}

/// `range` of `line` without the spaces at its ends.
fn trimmed(line: &str, range: Range<usize>) -> Range<usize> {
    let text = line.get(range.clone()).unwrap_or("");
    let start = range.start + (text.len() - text.trim_start().len());
    start..(start + text.trim().len())
}

/// The fields of a line: `key:: value` when it is the whole line, after its bullet or its box;
/// `[key:: value]` and `(key:: value)` anywhere. None in code.
pub fn fields_in(line: &str) -> Vec<FieldSpan> {
    if !line.contains("::") {
        return Vec::new();
    }
    let code = code_spans(line);
    let in_code = |i: usize| code.iter().any(|r| r.contains(&i));
    let mut out = enclosed_fields(line, &in_code);
    let start = line::text_start(line);
    if let Some(at) = line.get(start..).and_then(|r| r.find("::")).map(|i| start + i)
        && !in_code(at)
        && !out.iter().any(|f| f.whole.contains(&at))
        && line.get(start..at).is_some_and(is_line_key)
        // `std::vec` is a path: a value in letters is a space away.
        && !line.get(at + 2..).is_some_and(|v| v.starts_with(char::is_alphabetic))
    {
        let (key, value) = (trimmed(line, start..at), trimmed(line, at + 2..line.len()));
        // The brackets in its value are the value's: the line is one field.
        out = vec![FieldSpan { whole: start..line.len(), key, value, open: None }];
    }
    out
}

/// The fields between brackets and parentheses.
fn enclosed_fields(line: &str, in_code: &impl Fn(usize) -> bool) -> Vec<FieldSpan> {
    let mut out: Vec<FieldSpan> = Vec::new();
    let mut from = 0usize;
    while let Some(at) = line.get(from..).and_then(|r| r.find("::")).map(|i| from + i) {
        from = at + 2;
        if in_code(at) || out.len() >= MAX_FIELDS {
            continue;
        }
        let least = out.last().map_or(0, |f| f.whole.end);
        let Some((start, open)) =
            line.get(least..at).and_then(|r| r.char_indices().rfind(|(_, c)| "[](){}`".contains(*c)))
        else {
            continue;
        };
        let start = least + start;
        let close = match open {
            '[' => ']',
            '(' => ')',
            _ => continue,
        };
        let mut depth = 1usize;
        let end = line.get(at + 2..).and_then(|r| {
            r.char_indices().find(|(_, c)| {
                depth = if *c == open { depth + 1 } else { depth - usize::from(*c == close) };
                depth == 0
            })
        });
        let Some((end, _)) = end else { continue };
        let (end, key) = (at + 2 + end, trimmed(line, start + 1..at));
        if key.is_empty() {
            continue;
        }
        out.push(FieldSpan { whole: start..end + 1, key, value: trimmed(line, at + 2..end), open: Some(open) });
        from = end + 1;
    }
    out
}

/// A field's name without the marks it is dressed with (`**Due**` is `Due`).
fn bare_key(key: &str) -> String {
    key.trim_matches(|c: char| matches!(c, '*' | '~' | '_' | ' ')).to_string()
}

/// The fields of a line, names and values.
pub fn inline_fields(line: &str) -> Vec<(String, String)> {
    let part = |r: &Range<usize>| line.get(r.clone()).unwrap_or("");
    fields_in(line).iter().map(|f| (bare_key(part(&f.key)), part(&f.value).to_string())).collect()
}

/// A line without the fields written between brackets in it.
pub fn strip_fields(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut at = 0usize;
    for f in fields_in(line).iter().filter(|f| f.open.is_some()) {
        out.push_str(line.get(at..f.whole.start).unwrap_or(""));
        at = f.whole.end;
    }
    out.push_str(line.get(at..).unwrap_or(""));
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The tags of a piece of text, with their `#`, in the order written.
pub fn inline_tags(text: &str) -> Vec<String> {
    pyrite_formats::extract_tags(text).into_iter().map(|t| format!("#{t}")).collect()
}

/// A list item's text, cut at its block's id.
fn block_id(text: &str) -> Option<String> {
    let id = text.trim_end().rsplit_once(" ^")?.1;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| id.to_string())
}

/// Where a list item's text starts in `line`, and its status when it is a task. Any character may
/// be between the brackets, not only those Markdown knows.
fn item_start(line: &str) -> Option<(usize, Option<char>)> {
    let info = line::classify(line);
    match info.kind {
        BlockKind::ListTask { checked } => {
            let mark = if checked { 'x' } else { ' ' };
            // `[X]` is written as it is.
            let written =
                line.get(..info.prefix_len).and_then(|p| p.rsplit_once('[')).and_then(|(_, r)| r.chars().next());
            Some((info.prefix_len, written.or(Some(mark))))
        }
        BlockKind::ListBullet | BlockKind::ListNumbered => {
            let rest = line.get(info.prefix_len..)?;
            let mut chars = rest.chars();
            let status = match (chars.next(), chars.next(), chars.next(), chars.next()) {
                (Some('['), Some(c), Some(']'), Some(' ') | None) => Some(c),
                _ => None,
            };
            let len = status.map_or(0, |c| (c.len_utf8() + 3).min(rest.len()));
            Some((info.prefix_len + len, status))
        }
        _ => None,
    }
}

/// The first line of a note's text that isn't its properties, from 0.
pub fn first_line(text: &str) -> usize {
    let mut lines = text.lines().map(str::trim_end);
    if lines.next() != Some("---") {
        return 0;
    }
    lines.position(|l| l == "---").map_or(0, |end| end + 2)
}

/// Read a note's text.
pub fn read_text(text: &str) -> Read {
    let mut out = Read::default();
    let mut lines = text.lines().enumerate().peekable();
    if lines.next_if(|(_, l)| l.trim_end() == "---").is_some() {
        lines.find(|(_, l)| l.trim_end() == "---");
    }
    let mut fence = None;
    let mut heading: Option<String> = None;
    // The items a line may be nested in: their column and place.
    let mut open: Vec<(usize, usize)> = Vec::new();
    for (n, raw) in lines {
        if let Some(f) = fence {
            if line::fence_closes(raw, f) {
                fence = None;
            }
            continue;
        }
        fence = line::fence_open(raw.trim_start());
        if fence.is_some() {
            continue;
        }
        // A list in a quote (a callout) is a list too.
        let (_, line) = line::split_quotes(raw);
        let info = line::classify(line);
        if info.kind.heading_level().is_some() {
            heading = Some(line::heading_title(line.get(info.prefix_len..).unwrap_or("")).to_string());
            open.clear();
            continue;
        }
        let column = line::indent_columns(line);
        let fields = inline_fields(line);
        if let Some((start, status)) = item_start(line).filter(|_| out.items.len() < MAX_ITEMS) {
            open.retain(|(c, _)| *c < column);
            let text = line.get(start..).unwrap_or("").trim_end().to_string();
            open.push((column, out.items.len()));
            let parent = open.iter().rev().nth(1).map(|(_, i)| *i);
            let id = block_id(&text);
            out.items.push(Item {
                line: n,
                lines: 1,
                parent,
                status,
                text,
                heading: heading.clone(),
                fields,
                block_id: id,
            });
        } else if line.trim().is_empty() {
            // A blank line ends an item's text, not the list.
        } else if column > 0
            && let Some(item) = open.last().and_then(|(_, i)| out.items.get_mut(*i))
            && item.line + item.lines == n
        {
            item.lines += 1;
            item.text.push('\n');
            item.text.push_str(line.trim());
            item.fields.extend(fields);
        } else {
            open.clear();
            out.fields.extend(fields);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(line: &str) -> Vec<(String, String)> {
        inline_fields(line)
    }
    fn kv(k: &str, v: &str) -> (String, String) {
        (k.into(), v.into())
    }

    /// The forms of the documentation: a line of its own, brackets, parentheses, a name in bold.
    #[test]
    fn the_three_forms_of_a_field() {
        assert_eq!(pairs("Basic Field:: Some random Value"), [kv("Basic Field", "Some random Value")]);
        assert_eq!(pairs("**Bold Field**:: Nice!"), [kv("Bold Field", "Nice!")]);
        assert_eq!(
            pairs("I would rate this a [rating:: 9]! It was [mood:: ok]."),
            [kv("rating", "9"), kv("mood", "ok")]
        );
        assert_eq!(pairs("shown alone (key:: [[A (b)]]) here"), [kv("key", "[[A (b)]]")]);
        assert_eq!(pairs("- [ ] Mail David [due:: 2022-04-05]."), [kv("due", "2022-04-05")]);
        assert_eq!(pairs("- key:: [[A]], [[B]]"), [kv("key", "[[A]], [[B]]")]);
        assert_eq!(pairs("Noël:: Un jeu de console"), [kv("Noël", "Un jeu de console")]);
        assert_eq!(pairs("[🎅:: a console game]"), [kv("🎅", "a console game")]);
        assert_eq!(pairs("from:: [[Page|with:: colons]]"), [kv("from", "[[Page|with:: colons]]")]);
    }

    #[test]
    fn what_is_no_field() {
        for line in ["`a:: b`", "std::vec::Vec", "a sentence, then:: this", "[:: x]", "::", "[a:: b", "x `k:: v` y"] {
            assert_eq!(pairs(line), [], "{line}");
        }
    }

    #[test]
    fn a_field_s_places_are_its_own_bytes() {
        let line = "é (due:: 2026-01-02 ) à";
        let f = fields_in(line);
        let f = f.first().unwrap();
        assert_eq!(
            (line.get(f.whole.clone()), line.get(f.key.clone()), line.get(f.value.clone()), f.open),
            (Some("(due:: 2026-01-02 )"), Some("due"), Some("2026-01-02"), Some('('))
        );
        assert_eq!(strip_fields("Mail [due:: x] David (a:: b)"), "Mail David");
    }

    #[test]
    fn items_know_their_parent_their_heading_and_their_line() {
        let r = read_text(
            "---\na: 1\n---\n# Home\n- [ ] paint\n  the wall [cost:: 3]\n\t- [x] buy ^b1\n\t- [/] mix\n- plain\n\nend:: yes\n",
        );
        let seen: Vec<_> = r.items.iter().map(|i| (i.line, i.lines, i.parent, i.status, i.text.as_str())).collect();
        assert_eq!(
            seen,
            [
                (4, 2, None, Some(' '), "paint\nthe wall [cost:: 3]"),
                (6, 1, Some(0), Some('x'), "buy ^b1"),
                (7, 1, Some(0), Some('/'), "mix"),
                (8, 1, None, None, "plain"),
            ]
        );
        assert_eq!(r.items.first().and_then(|i| i.heading.as_deref()), Some("Home"));
        assert_eq!(r.items.get(1).and_then(|i| i.block_id.as_deref()), Some("b1"));
        assert_eq!(r.items.first().map(|i| i.fields.clone()), Some(vec![kv("cost", "3")]));
        assert_eq!(r.fields, [kv("end", "yes")], "an item's fields are its own");
    }

    #[test]
    fn code_holds_no_item_and_no_field() {
        assert_eq!(read_text("```\n- [ ] no\na:: b\n```\n"), Read::default());
    }

    proptest::proptest! {
        /// Whatever a line holds, the places of its fields are in it, in order, on characters' ends.
        #[test]
        fn hostile_lines_stay_in_bounds(line in "[-\\[\\](){}`:a é🎅*#> x]{0,60}") {
            let mut last = 0;
            for f in fields_in(&line) {
                assert!(f.whole.start >= last && f.whole.end <= line.len());
                for r in [&f.whole, &f.key, &f.value] {
                    assert!(line.get(r.clone()).is_some(), "{line:?} {r:?}");
                }
                last = f.whole.end;
            }
            let _ = read_text(&line);
        }
    }
}
