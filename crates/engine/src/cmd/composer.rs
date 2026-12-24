//! Note Composer (Obsidian's core plugin): text extracted to a new note, a selection or a
//! heading's section, and a note merged into another; its options say what an extraction
//! leaves and where a merged note's text goes. Besides, a note split by its headings into
//! notes of their own (as the community plugin Split by Heading does).

use std::ops::Range;
use std::path::{Path, PathBuf};

use pyrite_model::{Document, Pos, VaultPath};
use serde_json::json;

use crate::options::{ExtractLeaves, MergePlace};
use crate::params::NoParams;
use crate::shows::{List, Shows};
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

params! {
    pub struct Extract {
        /// The new note's name.
        title: String,
    }
}

params! {
    pub struct Merge {
        /// The note it merges into; default: the notes to choose from.
        path: Option<String>,
    }
}

params! {
    pub struct Split {
        /// The level of the headings that become notes (1 to 6); default: Composer Options'.
        level: Option<usize>,
        /// Only list the notes it would make (the window shows them before asking).
        dry_run: Option<bool>,
    }
}

params! {
    pub struct ComposerOptions {
        /// Where a merged note's text goes.
        merge_at: Option<MergePlace>,
        /// What takes the place of extracted text.
        after_extract: Option<ExtractLeaves>,
        /// The note the text is poured into ("" for none), with `{{content}}`, `{{fromTitle}}`,
        /// `{{newTitle}}`, `{{date}}`, `{{time}}`, `{{date:FORMAT}}`.
        template: Option<String>,
        /// Whether the window asks before a merge.
        confirm_merge: Option<bool>,
        /// The level of the headings Split Note by Headings makes notes of (1 to 6).
        split_level: Option<usize>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("link.extractSelection", "Extract Selection to Note", "Links › Refactor", extract_selection)
            .note("in the folder for new notes, with a number when the name is taken; a link takes its place (Composer Options)")
            .example(r#"{"title": "Extracted Note"}"#),
        CommandSpec::new("file.extractHeading", "Extract This Heading", "Links › Refactor", extract_heading)
            .note("the section of the heading at or above the caret goes to a note named after it; a link takes its place (Composer Options)")
            .when(has_heading_above)
            .files(),
        CommandSpec::new("file.merge", "Merge Notes", "Links › Refactor", merge)
            .shows(Shows::Picks("path", List::Files))
            .note("the open note's text goes into the one chosen (at its end, or its start: Composer Options), its properties that one lacks too; the links to it lead there; it is deleted as Delete File does")
            .example(r#"{"path": "Archive.md"}"#)
            .when(in_vault)
            .files(),
        CommandSpec::new("file.splitByHeadings", "Split Note by Headings", "Links › Refactor", split_by_headings)
            .note("each heading of the level (Composer Options' split level, `##` by default) becomes a note in the open note's folder, named after it (with a number when the name is taken), holding the text under it, deeper headings included; a link takes its place (Composer Options); the text before the first such heading stays; `dryRun` lists the notes it would make; the window asks first")
            .example(r#"{"level": 2}"#)
            .when(in_vault)
            .files(),
        CommandSpec::new("composer.setOptions", "Composer Options", "Settings › Note composer", set_options)
            .example(r#"{"mergeAt": "start"}"#)
            .keeps_document(),
    ]
}

fn extract_selection(s: &mut Session, v: Extract) -> CmdResult {
    let title = v.title.as_str().trim();
    let title = title.strip_suffix(".md").unwrap_or(title).trim();
    if title.is_empty() {
        return Err(CmdError::Params("`title` cannot be empty".into()));
    }
    if let Some(c) = pyrite_model::forbidden_name_char(title) {
        return Err(CmdError::Params(format!("a name can't contain {c:?} (nor any of / \\ : * ? \" < > |)")));
    }
    let text = s.selected_text();
    if text.is_empty() {
        return Err(CmdError::Params("select text to extract first".into()));
    }
    let (a, b) = s.tab.sel.ordered();
    extract(s, title, &text, a, b)
}

/// Note Composer's Extract this Heading: the section of the heading at or above the caret (to
/// the next heading as high) goes to a new note named after it, and a link takes its place.
fn extract_heading(s: &mut Session, _: NoParams) -> CmdResult {
    let line = heading_above(s).ok_or_else(|| CmdError::Disabled("no heading at or above the caret".into()))?;
    let lines = crate::cmd::anchors::heading_section(&s.tab.doc, line);
    let block = s.tab.doc.block(line).ok_or_else(|| CmdError::Disabled("no heading".into()))?;
    let title = note_name_from(&crate::cmd::document::heading_text(block));
    if title.is_empty() {
        return Err(CmdError::Disabled("the heading has no text to name a note".into()));
    }
    let body: Vec<&str> = lines.clone().skip(1).filter_map(|i| s.tab.doc.block(i)).map(|b| b.text.as_str()).collect();
    let text = body.join("\n").trim_matches('\n').to_string();
    let last = lines.end.saturating_sub(1);
    let end = Pos::new(last, s.tab.doc.block(last).map_or(0, |b| b.text.len()));
    extract(s, &title, &text, Pos::new(line, 0), end)
}

fn heading_above(s: &Session) -> Option<usize> {
    let caret = s.tab.sel.focus.block;
    (0..=caret).rev().find(|l| s.tab.doc.block(*l).is_some_and(|b| b.kind.heading_level().is_some()))
}

fn has_heading_above(s: &Session) -> Option<&'static str> {
    if heading_above(s).is_some() { None } else { Some("no heading at or above the caret") }
}

/// A heading's text as a note's name: what a name can't hold, and what a link can't (`# ^ [ ]`),
/// becomes a space.
pub(crate) fn note_name_from(heading: &str) -> String {
    let cleaned: String = heading
        .chars()
        .map(
            |c| if pyrite_model::forbidden_name_char(&c.to_string()).is_some() || "#^[]".contains(c) { ' ' } else { c },
        )
        .collect();
    let name = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    name.trim_start_matches('.').to_string()
}

/// `text` goes to a new note named `title` (with a number when the name is taken) in the folder
/// for new notes, and a link to it (or the note embedded, or nothing: Composer Options)
/// replaces `a..b` in the open note.
fn extract(s: &mut Session, title: &str, text: &str, a: Pos, b: Pos) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let folder = super::links::new_note_folder(s);
    let dir = if folder.is_empty() { root.clone() } else { root.join(VaultPath::new(&folder)?.as_str()) };
    crate::io::ensure_folder(&s.access, &dir)?;
    let path = crate::io::free_name(&dir, title, "md");
    let from = open_note(s).map(|n| n.note_name().to_string()).unwrap_or_default();
    let new_title = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let text = &composed(s, text, &from, &new_title)?;
    let (note, link) = write_note(s, &path, text)?;
    let at = s.tab.doc.delete_range(a, b)?;
    let to = s.tab.doc.insert_text(at, &link)?;
    s.tab.sel = crate::Selection::caret(to);
    Ok(json!({"extractedTo": path, "note": note.as_str(), "link": link}))
}

/// A new note at `path` (outside the open one): written, indexed; and what takes the place of
/// its text where it came from: a link to it, the note embedded or nothing (Composer Options).
fn write_note(s: &mut Session, path: &Path, text: &str) -> Result<(VaultPath, String), CmdError> {
    crate::io::write_text(&s.access, path, text)?;
    let note =
        crate::vault::note_path(s, path).ok_or_else(|| CmdError::Params("the new note is outside the vault".into()))?;
    s.graph.index_note(&note, text);
    s.files_version = s.files_version.wrapping_add(1);
    // By its name, unless another note has it: then by its path.
    let name = note.note_name().to_string();
    let shared = s.graph.notes().filter(|n| n.note_name() == name).count() > 1;
    let target = if shared { note.as_str().strip_suffix(".md").unwrap_or(note.as_str()).to_string() } else { name };
    let link = super::links::written_link(s, &target);
    let link = match s.options.extract_leaves {
        ExtractLeaves::Link => link,
        ExtractLeaves::Embed => format!("!{link}"),
        ExtractLeaves::Nothing => String::new(),
    };
    Ok((note, link))
}

/// Split by Heading: each heading of the level becomes a note of its own in the open note's
/// folder, named after it, holding the text under it (deeper headings with it), and a link
/// (or the note embedded, or nothing: Composer Options) takes its place. The text before the
/// first such heading, and a higher heading, stay. One undo step puts the note back; the new
/// notes stay.
fn split_by_headings(s: &mut Session, v: Split) -> CmdResult {
    let source = open_note(s).ok_or_else(|| CmdError::Disabled("open a note of the vault first".into()))?;
    let level = v.level.unwrap_or(s.options.split_level);
    if !(1..=6).contains(&level) {
        return Err(CmdError::Params("`level` is a heading's level, 1 to 6".into()));
    }
    let parts = parts_at(&s.tab.doc, level);
    if parts.is_empty() {
        return Err(CmdError::Disabled(format!("the note has no heading of level {level}")));
    }
    if let Some((lines, _)) = parts.iter().find(|(_, title)| title.is_empty()) {
        let line = lines.start.saturating_add(1);
        return Err(CmdError::Params(format!("the heading on line {line} has no text to name a note")));
    }
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let dir = root.join(source.as_str()).parent().map_or_else(|| root.clone(), Path::to_path_buf);
    let mut paths: Vec<PathBuf> = Vec::with_capacity(parts.len());
    for (_, title) in &parts {
        let path = free_name_besides(&dir, title, &paths);
        paths.push(path);
    }
    let names: Vec<String> = paths.iter().filter_map(|p| crate::io::vault_relative(&root, p)).collect();
    if v.dry_run == Some(true) {
        return Ok(json!({"level": level, "notes": names}));
    }
    let from = source.note_name().to_string();
    let mut leaves = Vec::with_capacity(parts.len());
    for ((lines, _), path) in parts.iter().zip(&paths) {
        let body: Vec<&str> =
            lines.clone().skip(1).filter_map(|i| s.tab.doc.block(i)).map(|b| b.text.as_str()).collect();
        let body = body.join("\n").trim_matches('\n').to_string();
        let title = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let text = composed(s, &body, &from, &title)?;
        leaves.push(write_note(s, path, &text)?.1);
    }
    // From the last part up: the lines before keep their places.
    for ((lines, _), leave) in parts.iter().zip(&leaves).rev() {
        replace_lines(&mut s.tab.doc, lines.clone(), leave)?;
    }
    let first = parts.first().map_or(0, |(lines, _)| lines.start);
    s.tab.sel = crate::Selection::caret(s.tab.doc.clamp(Pos::new(first, 0)));
    Ok(json!({"level": level, "notes": names, "links": leaves}))
}

/// The parts of `doc` under its headings of `level`: each one's lines (its heading first, to
/// the next heading as high) and the name of a note it makes.
fn parts_at(doc: &Document, level: usize) -> Vec<(Range<usize>, String)> {
    let level = u8::try_from(level).unwrap_or(u8::MAX);
    doc.blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.kind.heading_level() == Some(level))
        .map(|(i, b)| {
            let lines = crate::cmd::anchors::heading_section(doc, i);
            (lines, note_name_from(&crate::cmd::document::heading_text(b)))
        })
        .collect()
}

/// A free name for a note `stem` in `dir`: neither a file there nor one of `taken` (the notes
/// a split makes before it), with a number when it is.
fn free_name_besides(dir: &Path, stem: &str, taken: &[PathBuf]) -> PathBuf {
    let free = |p: &PathBuf| !crate::fsys::exists(p) && !taken.contains(p);
    let first = dir.join(format!("{stem}.md"));
    if free(&first) {
        return first;
    }
    (1..10_000u32).map(|n| dir.join(format!("{stem} {n}.md"))).find(free).unwrap_or(first)
}

/// Lines `lines` of `doc` give way to `leave` (a link, an embed), the blank lines that end them
/// kept; to nothing, their own line goes too.
fn replace_lines(doc: &mut Document, lines: Range<usize>, leave: &str) -> Result<(), CmdError> {
    let start = lines.start;
    let last = lines.clone().rev().find(|i| doc.block(*i).is_some_and(|b| !b.text.trim().is_empty())).unwrap_or(start);
    let end = Pos::new(last, doc.block(last).map_or(0, |b| b.text.len()));
    let at = doc.delete_range(Pos::new(start, 0), end)?;
    if !leave.is_empty() {
        doc.insert_text(at, leave)?;
    } else if start.saturating_add(1) < doc.blocks.len() {
        doc.delete_range(Pos::new(start, 0), Pos::new(start.saturating_add(1), 0))?;
    } else if let Some(before) = start.checked_sub(1) {
        let end_of = doc.block(before).map_or(0, |b| b.text.len());
        doc.delete_range(Pos::new(before, end_of), Pos::new(start, 0))?;
    }
    Ok(())
}

/// The open note, as a note of the vault.
fn open_note(s: &Session) -> Option<VaultPath> {
    s.tab.path.as_ref().and_then(|p| crate::vault::note_path(s, p))
}

fn in_vault(s: &Session) -> Option<&'static str> {
    if open_note(s).is_some() { None } else { Some("open a note of the vault first") }
}

/// Note Composer's Merge: the open note goes into another, which opens; the links to it are
/// rewritten to lead to the other, as a rename would.
fn merge(s: &mut Session, v: Merge) -> CmdResult {
    let source = open_note(s).ok_or_else(|| CmdError::Disabled("open a note of the vault first".into()))?;
    let Some(raw) = v.path else {
        return super::file::files_to_choose(s, |p| p.ends_with(".md") && p != source.as_str());
    };
    let target = VaultPath::new(raw.trim().trim_matches('/'))?;
    if target == source {
        return Err(CmdError::Params("a note can't merge into itself".into()));
    }
    if !s.graph.notes().any(|n| *n == target) {
        return Err(CmdError::Params(format!("no note `{}` in the vault", target.as_str())));
    }
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let source_file = root.join(source.as_str());
    super::workspace::leave(s)?;
    let (mut merged, _) = io::open_path(&s.access, &source_file)?;
    let yaml = pyrite_formats::frontmatter_source(&merged);
    pyrite_formats::set_frontmatter_source(&mut merged, "")?;
    let body = crate::recovery::text_of(&merged).unwrap_or_default().trim_matches('\n').to_string();
    let body = composed(s, &body, source.note_name(), target.note_name())?.trim_matches('\n').to_string();
    // What links to it, found while the index still knows it.
    let links = crate::relink::before(s, &source_file);
    let at_start = s.options.merge_at == MergePlace::Start;
    let done = crate::rewrite::each_note(s, [target.clone()], |doc| merge_into(doc, &body, &yaml, at_start))?;
    if let Some(problem) = done.failed.first() {
        return Err(CmdError::Failed(problem.clone()));
    }
    s.run("file.delete", &json!({"path": source.as_str()}))?;
    let target_file = root.join(target.as_str());
    let relinked = links.map(|b| crate::relink::after(s, b, &target_file));
    s.run("file.open", &json!({"path": target.as_str()}))?;
    s.loaded = true;
    Ok(json!({"merged": source.as_str(), "into": target.as_str(), "links": relinked}))
}

/// `content`, poured into Composer Options' template when there is one: `{{content}}`,
/// `{{fromTitle}}` (the note it comes from), `{{newTitle}}` (the note it goes to) and the dates
/// of Templates (`{{date}}`, `{{time}}`, `{{date:FORMAT}}`) replaced. A template without
/// `{{content}}` gets the text after it: none is lost.
fn composed(s: &Session, content: &str, from: &str, new_title: &str) -> Result<String, CmdError> {
    let name = s.options.composer_template.as_str();
    if name.is_empty() {
        return Ok(content.to_string());
    }
    let root = s.vault_root.as_ref().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let file = root.join(VaultPath::new(&format!("{}.md", name.strip_suffix(".md").unwrap_or(name)))?.as_str());
    let template = io::read_text(&s.access, &file, pyrite_model::MAX_DOC_BYTES)
        .map_err(|_| CmdError::Params(format!("no template note `{name}` (Settings › Note composer)")))?;
    let now = crate::clock::now();
    let dated = super::tools::fill_template(&template, new_title, &now, &s.options.date_format, &s.options.time_format);
    let titled = dated.replace("{{fromTitle}}", from).replace("{{newTitle}}", new_title);
    Ok(if titled.contains("{{content}}") {
        titled.replace("{{content}}", content)
    } else {
        format!("{}\n\n{content}", titled.trim_end())
    })
}

/// `body` and the properties of `yaml` that `doc` lacks join `doc`.
fn merge_into(doc: &mut pyrite_model::Document, body: &str, yaml: &str, at_start: bool) -> Result<usize, CmdError> {
    if !yaml.trim().is_empty() {
        let joined = merge_yaml(&pyrite_formats::frontmatter_source(doc), yaml);
        pyrite_formats::set_frontmatter_source(doc, &joined)?;
    }
    if !body.is_empty() {
        if doc.plain_text().trim().is_empty() {
            let end = doc.end();
            let start = Pos::new(0, 0);
            let at = doc.delete_range(start, end)?;
            doc.insert_text(at, body)?;
        } else if at_start {
            doc.insert_text(Pos::new(0, 0), &format!("{body}\n\n"))?;
        } else {
            doc.insert_text(doc.end(), &format!("\n\n{body}"))?;
        }
    }
    Ok(1)
}

/// The YAML `into`, with the top-level properties of `from` it lacks after its own (each with
/// the lines of its value).
fn merge_yaml(into: &str, from: &str) -> String {
    fn entries(yaml: &str) -> Vec<(String, Vec<&str>)> {
        let mut out: Vec<(String, Vec<&str>)> = Vec::new();
        for line in yaml.lines() {
            let top = !line.starts_with([' ', '\t', '-']) && !line.trim().is_empty();
            match (top, line.split_once(':'), out.last_mut()) {
                (true, Some((key, _)), _) => out.push((key.trim().to_string(), vec![line])),
                (_, _, Some((_, lines))) => lines.push(line),
                _ => {}
            }
        }
        out
    }
    let have: Vec<String> = entries(into).into_iter().map(|(k, _)| k).collect();
    let mut out = into.trim_end().to_string();
    for (key, lines) in entries(from) {
        if !have.contains(&key) {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&lines.join("\n"));
        }
    }
    out
}

fn set_options(s: &mut Session, v: ComposerOptions) -> CmdResult {
    if let Some(at) = v.merge_at {
        s.options.merge_at = at;
    }
    if let Some(leaves) = v.after_extract {
        s.options.extract_leaves = leaves;
    }
    if let Some(confirm) = v.confirm_merge {
        s.options.confirm_merge = confirm;
    }
    if let Some(level) = v.split_level {
        if !(1..=6).contains(&level) {
            return Err(CmdError::Params("`splitLevel` is a heading's level, 1 to 6".into()));
        }
        s.options.split_level = level;
    }
    if let Some(template) = v.template {
        s.options.composer_template = template.trim().trim_matches('/').to_string();
    }
    let report = s.options.save(&s.access, s.settings_dir().as_deref());
    Ok(
        json!({"mergeAt": s.options.merge_at.as_str(), "afterExtract": s.options.extract_leaves.as_str(), "template": s.options.composer_template, "confirmMerge": s.options.confirm_merge, "splitLevel": s.options.split_level, "settings": report}),
    )
}

#[cfg(test)]
mod tests {
    use super::merge_yaml;

    #[test]
    fn properties_the_note_lacks_join_it() {
        let into = "title: A\ntags:\n  - x";
        let from = "tags:\n  - y\nstatus: draft\nrefs:\n  - one\n  - two";
        assert_eq!(merge_yaml(into, from), "title: A\ntags:\n  - x\nstatus: draft\nrefs:\n  - one\n  - two");
        assert_eq!(merge_yaml("", "a: 1"), "a: 1");
    }
}
