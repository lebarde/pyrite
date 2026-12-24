//! The format converter: what other note apps write, rewritten across the vault in the
//! Markdown Pyrite reads (Roam's `^^highlight^^` and Bear's `::highlight::` as `==highlight==`,
//! Roam's `{{[[TODO]]}}` as a task, its `#[[tag]]` as a link). Code (fenced or inline) stays as
//! it is. Each note changed keeps its former text in its File Recovery history.

use pyrite_model::{BlockKind, Document, Pos};
use serde_json::json;

use crate::shows::{List, Shows};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// The conversions offered: id, what it does (shown, translated).
pub const CONVERSIONS: &[(&str, &str)] = &[
    ("all", "All of the conversions below"),
    ("roamHighlights", "Roam highlights: ^^text^^ to ==text=="),
    ("bearHighlights", "Bear highlights: ::text:: to ==text=="),
    ("roamTasks", "Roam to-dos: {{[[TODO]]}} and {{[[DONE]]}} to tasks"),
    ("roamTags", "Roam tags: #[[tag]] to [[tag]]"),
];

params! {
    pub struct ConvertFormats {
        /// `roamHighlights`, `bearHighlights`, `roamTasks`, `roamTags` or `all`. Without it: the
        /// conversions, to choose.
        conversion: Option<String>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("tools.convertFormats", "Convert Older Formats", "Tools › Notes", convert)
            .note("rewrites every note of the vault; code stays as it is; each note changed keeps its former text in its File Recovery history")
            .example(r#"{"conversion": "roamHighlights"}"#)
            .shows(Shows::Picks("conversion", List::Conversions))
            .when(|s| if s.vault_root.is_some() { None } else { Some("no vault is open") })
            .unrecorded(),
    ]
}

/// The conversions asked for.
#[derive(Clone, Copy, Default)]
struct Wanted {
    roam_highlights: bool,
    bear_highlights: bool,
    roam_tasks: bool,
    roam_tags: bool,
}

impl Wanted {
    fn of(id: &str) -> Option<Self> {
        let all = id == "all";
        let w = Wanted {
            roam_highlights: all || id == "roamHighlights",
            bear_highlights: all || id == "bearHighlights",
            roam_tasks: all || id == "roamTasks",
            roam_tags: all || id == "roamTags",
        };
        (w.roam_highlights || w.bear_highlights || w.roam_tasks || w.roam_tags).then_some(w)
    }
}

fn convert(s: &mut Session, v: ConvertFormats) -> CmdResult {
    let Some(id) = v.conversion else {
        let (ids, labels): (Vec<&str>, Vec<&str>) = CONVERSIONS.iter().copied().unzip();
        return Ok(json!({"conversions": ids, "labels": labels}));
    };
    let shown: String = id.chars().take(40).collect();
    let wanted = Wanted::of(&id).ok_or_else(|| CmdError::Params(format!("no conversion `{shown}`")))?;
    let notes: Vec<_> = s.graph.notes().cloned().collect();
    let done = crate::rewrite::each_note(s, notes, |doc| convert_note(doc, wanted))?;
    let mut answer = done.json("changes");
    if let Some(o) = answer.as_object_mut() {
        o.insert("conversion".into(), json!(id));
    }
    Ok(answer)
}

/// Convert a note's lines (not its code blocks); how many changes were made.
fn convert_note(doc: &mut Document, w: Wanted) -> Result<usize, CmdError> {
    let mut done = 0usize;
    for i in 0..doc.blocks.len() {
        let Some(b) = doc.block(i).filter(|b| b.kind != BlockKind::CodeBlock) else { continue };
        let (text, n) = convert_line(&b.text, w);
        if n > 0 {
            let end = Pos::new(i, b.text.len());
            doc.delete_range(Pos::new(i, 0), end)?;
            doc.insert_text(Pos::new(i, 0), &text)?;
            done = done.saturating_add(n);
        }
    }
    Ok(done)
}

/// One line converted, its inline code left alone; how many changes were made.
fn convert_line(line: &str, w: Wanted) -> (String, usize) {
    let mut out = String::with_capacity(line.len());
    let mut n = 0usize;
    for (code, part) in code_spans(line) {
        if code {
            out.push_str(part);
            continue;
        }
        let mut part = part.to_string();
        if w.roam_tasks {
            for (from, to) in
                [("{{[[TODO]]}}", "[ ]"), ("{{[[DONE]]}}", "[x]"), ("{{TODO}}", "[ ]"), ("{{DONE}}", "[x]")]
            {
                let found = part.matches(from).count();
                if found > 0 {
                    part = part.replace(from, to);
                    n = n.saturating_add(found);
                }
            }
        }
        if w.roam_tags {
            n = n.saturating_add(roam_tags(&mut part));
        }
        if w.roam_highlights {
            n = n.saturating_add(highlights(&mut part, "^^"));
        }
        if w.bear_highlights {
            n = n.saturating_add(highlights(&mut part, "::"));
        }
        out.push_str(&part);
    }
    // A task Roam wrote at the line's start, without a list's marker: it becomes a list item.
    let body = out.trim_start();
    let indent = out.len() - body.len();
    if n > 0 && w.roam_tasks && (body.starts_with("[ ] ") || body.starts_with("[x] ")) {
        out.insert_str(indent, "- ");
    }
    (out, n)
}

/// A line cut into its inline code spans (`true`) and the rest, in order.
fn code_spans(line: &str) -> Vec<(bool, &str)> {
    let mut parts = Vec::new();
    let (mut from, mut at) = (0, 0);
    while let Some(tick) = line.get(at..).and_then(|r| r.find('`')).map(|i| i + at) {
        let run = line.get(tick..).map_or(0, |r| r.len() - r.trim_start_matches('`').len());
        let fence = line.get(tick..tick + run).unwrap_or("`");
        // The span closes on a run of the same length.
        let mut search = tick + run;
        let close = loop {
            match line.get(search..).and_then(|r| r.find(fence)).map(|i| i + search) {
                Some(c) => {
                    let len = line.get(c..).map_or(0, |r| r.len() - r.trim_start_matches('`').len());
                    if len == run {
                        break Some(c);
                    }
                    search = c + len;
                }
                None => break None,
            }
        };
        match close {
            Some(c) => {
                parts.push((false, line.get(from..tick).unwrap_or("")));
                parts.push((true, line.get(tick..c + run).unwrap_or("")));
                from = c + run;
                at = from;
            }
            None => at = tick + run,
        }
    }
    parts.push((false, line.get(from..).unwrap_or("")));
    parts.retain(|(_, p)| !p.is_empty());
    parts
}

/// `#[[tag]]` → `[[tag]]`.
fn roam_tags(text: &mut String) -> usize {
    let mut n = 0;
    let mut at = 0;
    while let Some(i) = text.get(at..).and_then(|r| r.find("#[[")).map(|i| i + at) {
        if text.get(i + 3..).is_some_and(|r| r.find("]]").is_some_and(|close| close > 0)) {
            text.remove(i);
            n += 1;
        }
        at = i + 1;
    }
    n
}

/// `{mark}text{mark}` → `==text==`: the text neither empty nor starting or ending with a space,
/// the marks not inside a word (`std::vector::push` stays).
fn highlights(text: &mut String, mark: &str) -> usize {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut n = 0;
    let mut at = 0;
    while let Some(open) = text.get(at..).and_then(|r| r.find(mark)).map(|i| i + at) {
        let inner = open + mark.len();
        let before = text.get(..open).and_then(|t| t.chars().next_back());
        let Some(close) = text.get(inner..).and_then(|r| r.find(mark)).map(|i| i + inner) else { break };
        let body = text.get(inner..close).unwrap_or("");
        let after = text.get(close + mark.len()..).and_then(|t| t.chars().next());
        let fits = !body.is_empty() && body.trim() == body && !word(before) && !word(after);
        if fits {
            let replaced = format!("=={body}==");
            text.replace_range(open..close + mark.len(), &replaced);
            at = open + replaced.len();
            n += 1;
        } else {
            at = inner;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(line: &str) -> (String, usize) {
        convert_line(line, Wanted::of("all").unwrap_or_default())
    }

    #[test]
    fn older_formats_convert_outside_code() {
        assert_eq!(all("a ^^big^^ word"), ("a ==big== word".into(), 1));
        assert_eq!(all("::one:: and ::two::"), ("==one== and ==two==".into(), 2));
        assert_eq!(all("std::vector::push and key:: value"), ("std::vector::push and key:: value".into(), 0));
        assert_eq!(all("^^ spaced ^^"), ("^^ spaced ^^".into(), 0));
        assert_eq!(all("`^^code^^` but ^^this^^"), ("`^^code^^` but ==this==".into(), 1));
        assert_eq!(all("``a ` ^^b^^``"), ("``a ` ^^b^^``".into(), 0));
        assert_eq!(all("- {{[[TODO]]}} call"), ("- [ ] call".into(), 1));
        assert_eq!(all("  {{[[DONE]]}} done"), ("  - [x] done".into(), 1));
        assert_eq!(all("see #[[Big Idea]] and #tag"), ("see [[Big Idea]] and #tag".into(), 1));
        assert_eq!(all("#[[]] stays"), ("#[[]] stays".into(), 0));
        let only = Wanted::of("roamTags").unwrap_or_default();
        assert_eq!(convert_line("#[[a]] ^^b^^", only), ("[[a]] ^^b^^".into(), 1));
        assert!(Wanted::of("nothing").is_none());
    }
}
