//! A link's page preview: what the note, section or file it leads to holds, read without
//! opening it. The window shows it in a popover when the pointer rests on a link; agents read
//! the same answer.

use std::ops::Range;

use pyrite_model::{Document, Pos};
use serde_json::{Value, json};

use crate::attachments::{self, Embedded};
use crate::{CmdResult, CommandSpec, Session, params};

/// Most lines a preview carries: a preview is a glance, and its text travels as JSON.
const MAX_LINES: usize = 2000;

params! {
    /// Answers {"target", "kind": "note" | "image" | "file" | "missing" | "web"}, and for a note
    /// {"path", "text", "truncated"}, for a picture or another file {"path"}.
    pub struct Preview {
        /// The link's target, `Note`, `Note#Heading`, `Note#^block` (default: the link at `at`).
        target: Option<String>,
        /// A place in the note (default: the caret).
        at: Option<Pos>,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("link.preview", "Preview Link", "Links › Navigation", preview)
            .example(r#"{"target": "My Note#Heading"}"#)
            .keeps_document(),
    ]
}

fn preview(s: &mut Session, v: Preview) -> CmdResult {
    let (target, external) = super::links::link_target(s, v.target, v.at)?;
    if external {
        return Ok(json!({"target": target, "kind": "web"}));
    }
    let answer = |kind: &str, path: Option<String>| {
        let mut out = json!({"target": target, "kind": kind});
        if let (Value::Object(o), Some(path)) = (&mut out, path) {
            o.insert("path".into(), json!(path));
        }
        out
    };
    let vault_path = |s: &Session, p: &std::path::Path| crate::io::vault_relative(s.vault_root.as_ref()?, p);
    // `#Heading` alone: the open note's own section.
    let (name, part, _) = attachments::split_target(&target);
    if name.is_empty() {
        return Ok(with_text(answer("note", s.tab.path.as_deref().and_then(|p| vault_path(s, p))), &s.tab.doc, part));
    }
    Ok(match attachments::resolve(s, &target) {
        Some(Embedded::Note(p, part)) => {
            let path = vault_path(s, &p);
            if s.tab.path.as_deref() == Some(p.as_path()) {
                // The note open may hold what isn't saved yet.
                with_text(answer("note", path), &s.tab.doc, part)
            } else {
                let (doc, _) = crate::io::open_path(&s.access, &p)?;
                with_text(answer("note", path), &doc, part)
            }
        }
        Some(Embedded::Image(p)) => answer("image", vault_path(s, &p)),
        Some(Embedded::File(p)) => answer("file", vault_path(s, &p)),
        None => answer("missing", None),
    })
}

/// `out` with the text of `part` of `doc` (all of it without one).
fn with_text(mut out: Value, doc: &Document, part: Option<String>) -> Value {
    let lines = section(doc, part.as_deref());
    let truncated = lines.len() > MAX_LINES;
    let shown = lines.clone().take(MAX_LINES).filter_map(|i| doc.block(i)).map(|b| b.text.as_str());
    let text = shown.collect::<Vec<_>>().join("\n");
    if let Value::Object(o) = &mut out {
        o.insert("text".into(), json!(text));
        o.insert("truncated".into(), json!(truncated));
    }
    out
}

/// The lines `part` names: a heading and what is under it (to the next heading as high), or
/// the line ending with a `^block` id. A part the note doesn't have, or none: the whole note.
fn section(doc: &Document, part: Option<&str>) -> Range<usize> {
    let all = 0..doc.blocks.len();
    let Some(part) = part.map(str::trim).filter(|p| !p.is_empty()) else { return all };
    if let Some(id) = part.strip_prefix('^') {
        let marker = format!("^{id}");
        let line = doc.blocks.iter().position(|b| b.text.trim_end().ends_with(&marker));
        return line.map_or(all, |i| i..i.saturating_add(1));
    }
    let of = |b: &pyrite_model::Block| {
        b.text.trim().trim_start_matches('#').trim().trim_end_matches('#').trim_end().to_string()
    };
    let found = doc.blocks.iter().enumerate().find_map(|(i, b)| {
        let level = b.kind.heading_level()?;
        of(b).eq_ignore_ascii_case(part).then_some((i, level))
    });
    let Some((start, level)) = found else { return all };
    let after = doc.blocks.iter().enumerate().skip(start.saturating_add(1));
    let end = after.into_iter().find(|(_, b)| b.kind.heading_level().is_some_and(|l| l <= level)).map(|(i, _)| i);
    start..end.unwrap_or(doc.blocks.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str, part: Option<&str>) -> Vec<String> {
        let doc = Document::from_text(text).unwrap();
        section(&doc, part).filter_map(|i| doc.block(i)).map(|b| b.text.clone()).collect()
    }

    #[test]
    fn a_section_runs_to_the_next_heading_as_high() {
        let note = "# One\nintro\n## Two\ntext\n### Three\nmore\n## Four\nend";
        assert_eq!(lines(note, Some("Two")), vec!["## Two", "text", "### Three", "more"]);
        assert_eq!(lines(note, Some("four")), vec!["## Four", "end"], "as links match: any case");
        assert_eq!(lines(note, Some("Nowhere")).len(), 8, "a part it doesn't have: the note");
        assert_eq!(lines(note, None).len(), 8);
    }

    #[test]
    fn a_heading_in_a_code_block_is_no_heading() {
        let note = "# A\n```\n# B\n```\nend";
        assert_eq!(lines(note, Some("B")).len(), 5);
    }

    #[test]
    fn a_block_id_names_its_line() {
        assert_eq!(lines("one\ntwo ^part\nthree", Some("^part")), vec!["two ^part"]);
    }
}
