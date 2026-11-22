//! The pictures a note embeds (`![[photo.png]]`, `![](photo.png)`): one copied to the system
//! clipboard, or all of them shown full screen, one at a time, from the one at the caret.

use serde_json::json;

use crate::attachments::{self, Embedded, IMAGES};
use crate::io;
use crate::shows::Shows;
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Most pictures of a note the viewer goes through.
const MAX_PICTURES: usize = 500;

params! {
    pub struct Picture {
        /// The line (from 0) whose picture it is; default: the caret's.
        line: Option<usize>,
        /// Which of that line's pictures, from 0 (default: the first).
        nth: Option<usize>,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("embed.copyImage", "Copy Picture", "Media", copy)
            .note("the picture embedded on the caret's line (or the line given) goes to the system clipboard as a picture")
            .example(r#"{"line": 4}"#)
            .shows(Shows::CopyPicture)
            .when(|s| if note_has_picture(s) { None } else { Some("the note embeds no picture") })
            .keeps_document(),
        CommandSpec::new("embed.lightbox", "View Pictures Full Screen", "Media", view)
            .note("the note's pictures, full screen, from the caret's (or the line given); arrows go from one to the next")
            .example(r#"{"line": 4, "nth": 1}"#)
            .shows(Shows::Lightbox)
            .when(|s| if note_has_picture(s) { None } else { Some("the note embeds no picture") })
            .keeps_document(),
    ]
}

/// Whether an embed's target names a picture, by its extension.
fn is_picture(target: &str) -> bool {
    let name = attachments::split_target(target).0;
    let ext = pyrite_model::split_extension(&name).1.to_ascii_lowercase();
    IMAGES.contains(&ext.as_str())
}

/// The targets of the pictures a line embeds, in order.
fn names_on(b: &pyrite_model::Block) -> Vec<String> {
    if b.kind == pyrite_model::BlockKind::CodeBlock {
        return Vec::new();
    }
    let found = pyrite_render::inline::parse(&b.text, b.content_start()..b.text.len());
    let embeds = found.links.into_iter().filter(|l| l.kind == pyrite_render::inline::Kind::Embed);
    embeds.map(|l| l.target).filter(|t| is_picture(t)).collect()
}

/// A note of a vault is shown: its pictures can be found.
fn shows_a_note(s: &Session) -> bool {
    s.vault_root.is_some() && super::workspace::shows_a_note(s).is_none()
}

/// Whether the caret's line embeds a picture (a right click there offers it).
pub fn caret_has_picture(s: &Session) -> bool {
    shows_a_note(s) && s.tab.doc.block(s.tab.sel.focus.block).is_some_and(|b| !names_on(b).is_empty())
}

fn note_has_picture(s: &Session) -> bool {
    shows_a_note(s) && s.tab.doc.blocks.iter().any(|b| !names_on(b).is_empty())
}

/// The vault path of a picture the open note embeds, if the vault has it.
fn found(s: &Session, target: &str) -> Option<String> {
    match attachments::resolve(s, target)? {
        Embedded::Image(p) => io::vault_relative(s.vault_root.as_deref()?, &p),
        _ => None,
    }
}

/// The picture asked for: the line's (the caret's by default), its `nth`.
fn asked(s: &Session, v: &Picture) -> Result<(usize, usize), CmdError> {
    let line = v.line.unwrap_or(s.tab.sel.focus.block);
    let b = s.tab.doc.block(line).ok_or_else(|| CmdError::Params(format!("the note has no line {line}")))?;
    let nth = v.nth.unwrap_or(0);
    if nth < names_on(b).len() {
        Ok((line, nth))
    } else {
        Err(CmdError::Disabled(format!("no picture {nth} on line {line}")))
    }
}

fn copy(s: &mut Session, v: Picture) -> CmdResult {
    let (line, nth) = asked(s, &v)?;
    let target = s.tab.doc.block(line).map(names_on).and_then(|n| n.into_iter().nth(nth)).unwrap_or_default();
    let path = found(s, &target).ok_or_else(|| CmdError::Disabled(format!("“{target}” is not in the vault")))?;
    Ok(json!({"path": path}))
}

fn view(s: &mut Session, v: Picture) -> CmdResult {
    let wanted = if v.line.is_some() || caret_has_picture(s) { Some(asked(s, &v)?) } else { None };
    let mut pictures: Vec<String> = Vec::new();
    let mut index = 0;
    for (line, b) in s.tab.doc.blocks.iter().enumerate() {
        for (nth, target) in names_on(b).iter().enumerate() {
            if pictures.len() >= MAX_PICTURES {
                break;
            }
            if wanted == Some((line, nth)) {
                index = pictures.len();
            }
            // A picture the vault lacks is left out (its embed says so in the note).
            if let Some(path) = found(s, target) {
                pictures.push(path);
            }
        }
    }
    if pictures.is_empty() {
        return Err(CmdError::Disabled("none of the note's pictures is in the vault".into()));
    }
    let index = index.min(pictures.len() - 1);
    Ok(json!({"pictures": pictures, "index": index}))
}
