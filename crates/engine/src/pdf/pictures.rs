//! Pictures embedded alone on their line: found, read and decoded (with their transparency)
//! before the note is laid out.

use pyrite_model::Document;

/// A decoded picture: 8-bit RGB pixels, row after row, and its alpha if it has any; the
/// width its embed asks for (`![[a.png|300]]`), in pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
    pub alpha: Option<Vec<u8>>,
}

/// Most pictures drawn in one PDF.
pub const MAX_PICTURES: usize = 64;
/// Longest side a picture keeps (larger ones are scaled down), in pixels.
pub const MAX_PICTURE_SIDE: u32 = 2000;

/// The embed alone on a line (`![[a.png|300]]`, `![alt](a.png)`): its target as written,
/// and the width asked for.
pub(super) fn picture_embed(line: &str) -> Option<(String, Option<f32>)> {
    let t = line.trim();
    let inner = if let Some(rest) = t.strip_prefix("![[") {
        rest.strip_suffix("]]")?
    } else {
        let rest = t.strip_prefix("![")?;
        let (_, url) = rest.split_once("](")?;
        url.strip_suffix(')')?
    };
    if inner.is_empty() || inner.contains("]]") || inner.contains("![") {
        return None;
    }
    let (_, _, size) = crate::attachments::split_target(inner);
    Some((inner.to_string(), size))
}

/// The pictures the note embeds alone on a line, decoded (those that can't be read or
/// decoded are left out: their embed prints as text).
pub fn load_pictures(s: &crate::Session, doc: &Document) -> std::collections::HashMap<String, Picture> {
    let mut out = std::collections::HashMap::new();
    for b in &doc.blocks {
        if out.len() >= MAX_PICTURES {
            break;
        }
        let Some((target, _)) = picture_embed(&b.text) else { continue };
        if out.contains_key(&target) {
            continue;
        }
        // A picture from the internet as the window shows it: only with consent.
        let bytes = if crate::remote::is_remote(&target) {
            if !s.remote_allowed(doc_path(s, doc).as_deref()) {
                continue;
            }
            let Ok(bytes) = crate::remote::fetch(&target, s.remote_cache.as_deref()) else { continue };
            bytes
        } else {
            let Some(crate::attachments::Embedded::Image(path)) = crate::attachments::resolve(s, &target) else {
                continue;
            };
            let Ok(bytes) = crate::attachments::read(s, &path) else { continue };
            bytes
        };
        let Ok(img) = image::load_from_memory(&bytes) else { continue };
        let img = if img.width().max(img.height()) > MAX_PICTURE_SIDE {
            img.thumbnail(MAX_PICTURE_SIDE, MAX_PICTURE_SIDE)
        } else {
            img
        };
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        let raw = rgba.into_raw();
        let mut rgb = Vec::with_capacity(raw.len() / 4 * 3);
        let mut alpha = Vec::with_capacity(raw.len() / 4);
        for &[r, g, b, a] in raw.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[r, g, b]);
            alpha.push(a);
        }
        let alpha = alpha.iter().any(|a| *a < 255).then_some(alpha);
        out.insert(target, Picture { width, height, rgb, alpha });
    }
    out
}

/// The note's file, for the consent its pictures from the internet need: the active note's
/// when `doc` is the open one.
fn doc_path(s: &crate::Session, doc: &Document) -> Option<std::path::PathBuf> {
    match (&doc.path, s.vault_root.as_ref()) {
        (Some(p), Some(root)) if doc.path != s.tab.doc.path => Some(root.join(p.as_str())),
        _ => s.tab.path.clone(),
    }
}
