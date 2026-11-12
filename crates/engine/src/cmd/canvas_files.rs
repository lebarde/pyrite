//! Canvas commands between cards and the vault's files: a text card made a note, a note card
//! given another file or narrowed to a heading or a block, a group's background picture, and
//! the board exported as a PNG picture ([`crate::canvas::png`]).

use std::path::PathBuf;

use serde_json::json;

use super::canvas_arrange::editable;
use crate::canvas::CanvasView;
use crate::shows::{List, Shows};
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

/// Most files listed to choose from.
const MAX_FILES: usize = 10_000;
/// Most headings and blocks listed for a note card.
const MAX_PARTS: usize = 2_000;

crate::choice! {
    /// How a group's picture fills it.
    pub enum Fill {
        /// All of the group, cut to it.
        Cover = "cover",
        /// All of the picture, within the group.
        Ratio = "ratio",
        /// Tiled at its own size.
        Repeat = "repeat",
    }
}

params! {
    pub struct ConvertToFile {
        /// A text card.
        id: String,
        /// Default: the card's first line.
        name: Option<String>,
        /// Default: the location for new notes.
        folder: Option<String>,
    }
}

params! {
    pub struct SwapFile {
        /// A note or file card.
        id: String,
        /// A file of the vault; without it, the vault's files to choose from.
        file: Option<String>,
    }
}

params! {
    pub struct NarrowCard {
        /// A note card.
        id: String,
        /// "#Heading" or "#^block"; "" for the whole note; without it, the note's headings and blocks.
        subpath: Option<String>,
    }
}

params! {
    pub struct GroupBackground {
        /// A group.
        id: String,
        /// A picture of the vault; "" for none; without it, the vault's pictures to choose from.
        file: Option<String>,
        /// Default "cover".
        fill: Option<Fill>,
    }
}

params! {
    pub struct ExportPng {
        /// Where to write it; default: beside the canvas, under its name.
        path: Option<String>,
        /// Pixels per unit of the board, 0.05 to 4; default 1.
        scale: Option<f64>,
    }
}

fn open(s: &Session) -> Option<&'static str> {
    if s.tab.canvas.is_some() { None } else { Some("no canvas is open") }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("canvas.convertToFile", "Convert to File", "Canvas", convert_to_file)
            .not_in_palette()
            .note("a text card becomes a note of the vault, shown on the card")
            .example(r#"{"id": "abc", "name": "Idea"}"#)
            .when(editable)
            .keeps_document(),
        CommandSpec::new("canvas.swapFile", "Swap File", "Canvas", swap_file)
            .shows(Shows::Picks("file", List::Files))
            .example(r#"{"id": "abc", "file": "Notes/B.md"}"#)
            .when(editable)
            .keeps_document(),
        CommandSpec::new("canvas.narrowCard", "Show Part of Note", "Canvas", narrow_card)
            .shows(Shows::Picks("subpath", List::Parts))
            .example(r##"{"id": "abc", "subpath": "#Ideas"}"##)
            .when(editable)
            .keeps_document(),
        CommandSpec::new("canvas.setGroupBackground", "Set Group Background", "Canvas", group_background)
            .shows(Shows::Picks("file", List::Pictures))
            .example(r#"{"id": "abc", "file": "pictures/sky.png", "fill": "cover"}"#)
            .when(editable)
            .keeps_document(),
        CommandSpec::new("canvas.exportPng", "Export as Image", "Canvas", export_png)
            .note("the whole board as a PNG picture, in the theme's colours")
            .when(open)
            .keeps_document(),
    ]
}

fn board(s: &mut Session) -> Result<&mut CanvasView, CmdError> {
    s.tab.canvas.as_mut().ok_or_else(|| CmdError::Disabled("no canvas is open".into()))
}

fn short(id: &str) -> String {
    id.chars().take(40).collect()
}

fn no_card(id: &str) -> CmdError {
    CmdError::Params(format!("no card `{}`", short(id)))
}

/// The card `id`'s kind, its file, and its text.
fn card_of(s: &Session, id: &str) -> Result<(String, Option<String>, Option<String>), CmdError> {
    let view = s.tab.canvas.as_ref().ok_or_else(|| CmdError::Disabled("no canvas is open".into()))?;
    let c = view.canvas.card(id).ok_or_else(|| no_card(id))?;
    Ok((c.kind.clone(), c.file.clone(), c.text.clone()))
}

/// A vault file named by the user: its vault path, if it is there.
fn vault_file(s: &Session, file: &str) -> Result<String, CmdError> {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let file = file.trim().trim_start_matches('/');
    let vp = pyrite_model::VaultPath::new(file)?;
    if !io::exists(&s.access, &root.join(vp.as_str())) {
        return Err(CmdError::Params(format!("no file `{}` in the vault", short(file))));
    }
    Ok(vp.as_str().to_string())
}

/// A note's name from a card's text: its first line, without its marks.
fn name_from(text: &str) -> String {
    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let first = first.trim_start_matches('#').trim();
    let cleaned: String = first.chars().filter(|c| !matches!(c, '*' | '_' | '=' | '`' | '[' | ']')).take(80).collect();
    if cleaned.trim().is_empty() {
        return crate::options::DEFAULT_NOTE_NAME.to_string();
    }
    crate::appearance::file_name(cleaned.trim())
}

fn convert_to_file(s: &mut Session, v: ConvertToFile) -> CmdResult {
    let (kind, _, text) = card_of(s, &v.id)?;
    if kind != "text" {
        return Err(CmdError::Params("only a text card becomes a file".into()));
    }
    let text = text.unwrap_or_default();
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let default = super::links::new_note_folder(s);
    let folder = v.folder.as_deref().unwrap_or(&default).trim_matches('/');
    let dir = if folder.is_empty() { root.clone() } else { root.join(pyrite_model::VaultPath::new(folder)?.as_str()) };
    let name = match v.name.as_deref().map(str::trim) {
        Some(n) if !n.is_empty() => crate::appearance::file_name(n),
        _ => name_from(&text),
    };
    let name = name.strip_suffix(".md").unwrap_or(&name).to_string();
    io::ensure_folder(&s.access, &dir)?;
    let path = io::free_name(&dir, &name, "md");
    let rel = io::vault_relative(&root, &path)
        .ok_or_else(|| CmdError::Failed("the note would be outside the vault".into()))?;
    io::write_text(&s.access, &path, &text)?;
    s.files_version = s.files_version.wrapping_add(1);
    let access = s.access.clone();
    let id = v.id.clone();
    let file = rel.clone();
    let changed = board(s)?.change(&access, |c| {
        let card = c.card_mut(&id).ok_or_else(|| no_card(&id))?;
        card.kind = "file".into();
        card.file = Some(file);
        card.text = None;
        card.subpath = None;
        Ok(())
    });
    if let Err(e) = changed {
        // The card stays as it was: so does the vault.
        let _ = io::delete_file(&s.access, &path);
        return Err(e);
    }
    Ok(json!({"id": v.id, "file": rel}))
}

fn swap_file(s: &mut Session, v: SwapFile) -> CmdResult {
    let (kind, ..) = card_of(s, &v.id)?;
    if kind != "file" {
        return Err(CmdError::Params("only a note or file card shows a file".into()));
    }
    let Some(file) = v.file.as_deref() else {
        let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
        let tree = io::scan_vault(&s.access, &root)?;
        let mut files: Vec<String> = tree.notes().take(MAX_FILES).map(|p| p.as_str().to_string()).collect();
        files.retain(|f| !super::canvas::is_canvas(std::path::Path::new(f)));
        files.sort();
        return Ok(json!({"files": files}));
    };
    let file = vault_file(s, file)?;
    let access = s.access.clone();
    let id = v.id.clone();
    let to = file.clone();
    board(s)?.change(&access, |c| {
        let card = c.card_mut(&id).ok_or_else(|| no_card(&id))?;
        card.file = Some(to);
        card.subpath = None;
        Ok(())
    })?;
    Ok(json!({"id": v.id, "file": file}))
}

/// The headings (`#Heading`) and blocks (`#^id`) of the note `file`, to narrow a card to.
fn parts_of(s: &Session, file: &str) -> Result<Vec<String>, CmdError> {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let (doc, _) = io::open_path(&s.access, &root.join(file))?;
    let heads = super::document::headings(&doc)
        .into_iter()
        .map(|(_, text, _)| format!("#{}", super::document::heading_anchor(&text)));
    let blocks = doc.blocks.iter().filter_map(|b| super::anchors::block_id(&b.text).map(|id| format!("#^{id}")));
    Ok(heads.chain(blocks).take(MAX_PARTS).collect())
}

fn narrow_card(s: &mut Session, v: NarrowCard) -> CmdResult {
    let (kind, file, _) = card_of(s, &v.id)?;
    let file = file.filter(|f| kind == "file" && f.to_ascii_lowercase().ends_with(".md"));
    let file = file.ok_or_else(|| CmdError::Params("only a note card shows part of a note".into()))?;
    let Some(part) = v.subpath.as_deref().map(str::trim) else {
        return Ok(json!({"subpaths": parts_of(s, &file)?}));
    };
    let part = match part {
        "" | "#" => None,
        p if p.starts_with('#') => Some(p.to_string()),
        p => Some(format!("#{p}")),
    };
    if let Some(p) = &part {
        if p.chars().count() > 500 {
            return Err(CmdError::Params("a part's name is at most 500 characters".into()));
        }
        let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
        let (doc, _) = io::open_path(&s.access, &root.join(&file))?;
        let name = p.get(1..).unwrap_or("");
        if super::anchors::anchor_line(&doc, name).is_none() {
            return Err(CmdError::Params(format!("“{}” has no heading or block `{}`", short(&file), short(name))));
        }
    }
    let access = s.access.clone();
    let id = v.id.clone();
    let narrowed = part.clone();
    board(s)?.change(&access, |c| {
        c.card_mut(&id).ok_or_else(|| no_card(&id))?.subpath = narrowed;
        Ok(())
    })?;
    Ok(json!({"id": v.id, "subpath": part}))
}

fn group_background(s: &mut Session, v: GroupBackground) -> CmdResult {
    let (kind, ..) = card_of(s, &v.id)?;
    if kind != "group" {
        return Err(CmdError::Params("only a group has a background".into()));
    }
    let Some(file) = v.file.as_deref() else {
        let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
        let tree = io::scan_vault(&s.access, &root)?;
        let mut pictures = crate::attachments::media(&tree, MAX_FILES);
        pictures.retain(|f| is_picture(f));
        return Ok(json!({"pictures": pictures}));
    };
    let file = if file.trim().is_empty() {
        None
    } else {
        if !is_picture(file) {
            return Err(CmdError::Params(format!(
                "a background is a picture ({})",
                crate::attachments::IMAGES.join(", ")
            )));
        }
        Some(vault_file(s, file)?)
    };
    let fill = v.fill.filter(|f| *f != Fill::Cover).map(|f| f.as_str().to_string());
    let access = s.access.clone();
    let id = v.id.clone();
    let (pic, style) = (file.clone(), fill.clone());
    board(s)?.change(&access, |c| {
        let g = c.card_mut(&id).ok_or_else(|| no_card(&id))?;
        g.background_style = pic.as_ref().and(style);
        g.background = pic;
        Ok(())
    })?;
    Ok(json!({"id": v.id, "file": file, "fill": fill.unwrap_or_else(|| "cover".into())}))
}

fn is_picture(file: &str) -> bool {
    let ext = file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    crate::attachments::IMAGES.contains(&ext.as_str())
}

/// Most pictures read for one export, and their longest side.
const MAX_PICTURES: usize = 256;
const MAX_PICTURE_SIDE: u32 = 2000;

fn export_png(s: &mut Session, v: ExportPng) -> CmdResult {
    let view = s.tab.canvas.as_ref().ok_or_else(|| CmdError::Disabled("no canvas is open".into()))?;
    let dest: PathBuf = match v.path.as_deref().map(str::trim) {
        Some("") => return Err(CmdError::Params("`path` is empty".into())),
        Some(p) => super::file::resolve_path(s, p),
        None => {
            let stem =
                view.path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Canvas".into());
            let dir = view.path.parent().map(std::path::Path::to_path_buf).unwrap_or_default();
            io::free_name(&dir, &stem, "png")
        }
    };
    let root = s.vault_root.clone();
    let read = std::cell::Cell::new(0usize);
    let picture = |file: &str| -> Option<image::RgbaImage> {
        if !is_picture(file) || read.get() >= MAX_PICTURES {
            return None;
        }
        read.set(read.get() + 1);
        let path = root.as_ref()?.join(pyrite_model::VaultPath::new(file).ok()?.as_str());
        let bytes = crate::attachments::read(s, &path).ok()?;
        let img = image::load_from_memory(&bytes).ok()?;
        let img = if img.width().max(img.height()) > MAX_PICTURE_SIDE {
            img.thumbnail(MAX_PICTURE_SIDE, MAX_PICTURE_SIDE)
        } else {
            img
        };
        Some(img.to_rgba8())
    };
    let note = |file: &str, part: Option<&str>| -> Option<String> {
        let path = root.as_ref()?.join(pyrite_model::VaultPath::new(file).ok()?.as_str());
        let (doc, _) = io::open_path(&s.access, &path).ok()?;
        let lines = super::preview::section(&doc, part.map(|p| p.trim_start_matches('#')));
        Some(lines.filter_map(|i| doc.block(i)).map(|b| b.text.as_str()).take(200).collect::<Vec<_>>().join("\n"))
    };
    let look = crate::canvas::png::Look::of(&s.appearance);
    let src = crate::canvas::png::Sources { picture: &picture, note: &note };
    let scale = v.scale.filter(|k| k.is_finite()).map_or(1.0, |k| k as f32);
    let (bytes, width, height) = crate::canvas::png::export(&view.canvas, &look, &src, scale)?;
    let written = io::write_bytes(&s.access, &dest, &bytes)?;
    s.files_version = s.files_version.wrapping_add(1);
    let shown = s
        .vault_root
        .as_ref()
        .and_then(|r| io::vault_relative(r, &written))
        .map_or_else(|| json!(written), |r| json!(r));
    Ok(json!({"path": shown, "width": width, "height": height, "bytes": bytes.len()}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_names_its_note_by_its_first_line() {
        assert_eq!(name_from("\n# My **idea**\nmore"), "My idea");
        assert_eq!(name_from(""), crate::options::DEFAULT_NOTE_NAME);
        assert!(is_picture("a/B.PNG") && !is_picture("a.pdf"));
    }
}
