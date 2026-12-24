//! A note's Markdown taken apart for the map: its names, its tags, its headings, its sentences; what isn't
//! language is left out (code blocks, formulas, addresses, the names of embedded files), for it
//! would make neighbours of two notes that share a syntax.

use pyrite_atlas::Read;

/// The parts of the note at `path` (in the vault), whose file holds `text`.
pub fn fields(path: &str, text: &str) -> Read {
    let name = path.rsplit('/').next().unwrap_or(path);
    let mut out = Read { title: name.strip_suffix(".md").unwrap_or(name).to_string(), ..Read::default() };
    let properties = pyrite_formats::text_properties(text);
    for alias in ["aliases", "alias"].iter().filter_map(|k| properties.get(*k)).flat_map(|v| v.items()) {
        out.title.push_str(" · ");
        out.title.push_str(&alias);
    }
    out.tags = crate::graph::tags_in(text, &properties).into_iter().collect();
    let mut fence: Option<&str> = None;
    for line in after_frontmatter(text).lines() {
        let start = line.trim_start();
        let mark = ["```", "~~~", "$$"].into_iter().find(|m| start.starts_with(m));
        if let Some(open) = fence {
            // (`$$` may close at the end of its line.)
            let closes = mark == Some(open) || (open == "$$" && start.ends_with("$$"));
            fence = (!closes).then_some(open);
            continue;
        }
        if let Some(mark) = mark {
            let whole = mark == "$$" && start.len() > 2 && start.trim_end().ends_with("$$");
            fence = (!whole).then_some(mark);
            continue;
        }
        let heading = start.starts_with('#') && start.trim_start_matches('#').starts_with(' ');
        let to = if heading { &mut out.headings } else { &mut out.body };
        said(line, to);
        to.push('\n');
    }
    out
}

/// `text` without the properties at its top.
fn after_frontmatter(text: &str) -> &str {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text.strip_prefix("---").filter(|r| r.starts_with(['\n', '\r'])) else { return text };
    let mut at = 0;
    for line in rest.split_inclusive('\n') {
        at += line.len();
        if line.trim_end() == "---" {
            return rest.get(at..).unwrap_or("");
        }
    }
    text
}

/// What a line says: a link by the words it shows, no address, no formula, no tag (counted apart).
fn said(line: &str, out: &mut String) {
    let mut rest = line;
    while let Some(at) = rest.find(['[', '$', 'h', '#', '(', '<']) {
        let (before, from) = rest.split_at_checked(at).unwrap_or((rest, ""));
        out.push_str(before);
        let first = from.chars().next().map_or(1, char::len_utf8);
        let skipped = wikilink(from, before.ends_with('!'), out)
            .or_else(|| formula(from))
            .or_else(|| address(from))
            .or_else(|| tag(from, before));
        if skipped.is_none() {
            out.push_str(from.get(..first).unwrap_or(""));
        }
        rest = from.get(skipped.unwrap_or(first)..).unwrap_or("");
    }
    out.push_str(rest);
}

/// `[[target|shown]]`: its shown text, else its target's name. How long it is.
fn wikilink(from: &str, embedded: bool, out: &mut String) -> Option<usize> {
    let inner = from.strip_prefix("[[")?;
    let end = inner.find("]]")?;
    let inside = inner.get(..end)?;
    let (target, shown) = inside.split_once('|').map_or((inside, None), |(t, s)| (t, Some(s)));
    // (An embed's alias is a size, its target a picture's file name.)
    if !(embedded && target.contains('.')) {
        out.push_str(shown.filter(|_| !embedded).unwrap_or_else(|| target.rsplit('/').next().unwrap_or(target)));
    }
    Some(end + 4)
}

/// `$…$`, as notes write formulas: nothing blank inside its edges.
fn formula(from: &str) -> Option<usize> {
    let inner = from.strip_prefix('$')?;
    let end = inner.find('$')?;
    let inside = inner.get(..end)?;
    let is_one = !inside.is_empty() && !inside.starts_with(' ') && !inside.ends_with(' ');
    is_one.then_some(end + 2)
}

/// An address (`https://…`, `(picture.png)` after a link's text, an HTML tag): up to its end.
fn address(from: &str) -> Option<usize> {
    if from.starts_with("http://") || from.starts_with("https://") {
        return Some(from.find(|c: char| c.is_whitespace() || c == ')' || c == '>').unwrap_or(from.len()));
    }
    if from.starts_with('<') && from.chars().nth(1).is_some_and(|c| c.is_ascii_alphabetic() || c == '/') {
        return from.find('>').map(|i| i + 1);
    }
    let inner = from.strip_prefix('(')?;
    let end = inner.find(')')?;
    let inside = inner.get(..end)?;
    let is_path = !inside.contains(' ') && (inside.contains('/') || inside.contains('.'));
    is_path.then_some(end + 2)
}

/// `#tag`, after a space or at the start.
fn tag(from: &str, before: &str) -> Option<usize> {
    let word = from.strip_prefix('#').filter(|w| w.starts_with(char::is_alphanumeric))?;
    let alone = before.is_empty() || before.ends_with(char::is_whitespace);
    alone.then(|| word.find(|c: char| !(c.is_alphanumeric() || "-_/".contains(c))).unwrap_or(word.len()) + 1)
}
