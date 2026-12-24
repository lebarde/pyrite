//! A link's page preview: what the note, section or file it leads to holds, read without
//! opening it. The window shows it in a popover when the pointer rests on a link; agents read
//! the same answer.

use crate::shows::Shows;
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

/// Where the pointer resting on a link shows its preview, with their names: Obsidian's
/// sources that Pyrite has.
pub const SOURCES: &[(&str, &str)] = &[
    ("editor", "Editor"),
    ("reading", "Reading view"),
    ("files", "Files"),
    ("backlinks", "Backlinks"),
    ("outgoing", "Outgoing links"),
    ("bookmarks", "Bookmarks"),
    ("graph", "Graph view"),
];

params! {
    pub struct PreviewModifier {
        /// Where: editor, reading, files, backlinks, outgoing, bookmarks or graph. Without it:
        /// each, with whether it needs Mod.
        source: Option<String>,
        /// Whether Mod must be held for the preview to show (default: the other way).
        value: Option<bool>,
    }
}

/// Whether hovering a link in `source` shows its preview only while Mod is held.
pub fn needs_mod(s: &Session, source: &str) -> bool {
    !s.options.preview_without_mod.iter().any(|x| x == source)
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new(
            "link.setPreviewModifier",
            "Require Mod for Page Preview",
            "Settings › Page preview",
            set_modifier,
        )
        .note("per source: hovering a link there shows its preview only while Mod (Ctrl, ⌘) is held")
        .shows(Shows::SettingsAt("previewMod-editor"))
        .example(r#"{"source": "editor", "value": false}"#)
        .keeps_document(),
        CommandSpec::new("link.preview", "Preview Link", "Links › Navigation", preview)
            .shows(Shows::Popover)
            .example(r#"{"target": "My Note#Heading"}"#)
            .keeps_document(),
    ]
}

fn set_modifier(s: &mut Session, v: PreviewModifier) -> CmdResult {
    let Some(asked) = v.source else {
        let each: serde_json::Map<String, Value> =
            SOURCES.iter().map(|(id, _)| ((*id).to_string(), json!(needs_mod(s, id)))).collect();
        return Ok(json!({"sources": each}));
    };
    let Some((source, _)) = SOURCES.iter().find(|(id, _)| *id == asked) else {
        let names: Vec<&str> = SOURCES.iter().map(|(id, _)| *id).collect();
        return Err(crate::CmdError::Params(format!("`source` is one of {}", names.join(", "))));
    };
    let needed = v.value.unwrap_or(!needs_mod(s, source));
    let free = &mut s.options.preview_without_mod;
    free.retain(|x| x != source);
    if !needed {
        free.push((*source).to_string());
        free.sort();
    }
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    Ok(json!({"source": source, "value": needed, "settings": report}))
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
pub fn section(doc: &Document, part: Option<&str>) -> Range<usize> {
    let all = 0..doc.blocks.len();
    let Some(part) = part.map(str::trim).filter(|p| !p.is_empty()) else { return all };
    let Some(line) = crate::cmd::anchors::anchor_line(doc, part) else { return all };
    if part.starts_with('^') { line..line.saturating_add(1) } else { crate::cmd::anchors::heading_section(doc, line) }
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
