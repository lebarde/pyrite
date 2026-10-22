//! Attachments: the vault's files that aren't notes (images, PDFs…), embedded with
//! `![[picture.png]]` or `![alt](picture.png)`. [`resolve`] finds the file an embed names (a
//! path from the vault's root, from the note's folder, or a file name anywhere in the vault,
//! the shortest path first); `file.addAttachment` copies a file into the attachments folder
//! (Settings › Files and links) and embeds it.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use std::path::PathBuf;

use pyrite_model::VaultItem;

use crate::{CmdError, Session, io};

/// Largest attachment read for display.
pub const MAX_ATTACHMENT: usize = 32 * 1024 * 1024;

/// Image file extensions shown as pictures.
pub const IMAGES: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// The files a canvas offers as media (`canvas.addMedia`): pictures, PDFs, sound, video.
pub const MEDIA: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "pdf", "mp3", "wav", "ogg", "m4a", "flac", "mp4", "webm", "mov",
    "mkv",
];

/// Whether a file name is a medium ([`MEDIA`]).
pub fn is_media(name: &str) -> bool {
    MEDIA.contains(&ext_of(name).as_str())
}

/// The vault's media files, by their path in it, sorted (at most `max`).
pub fn media(tree: &VaultItem, max: usize) -> Vec<String> {
    fn walk(item: &VaultItem, out: &mut Vec<String>, max: usize) {
        match item {
            VaultItem::Folder { children, .. } => {
                for c in children {
                    if out.len() >= max {
                        return;
                    }
                    walk(c, out, max);
                }
            }
            VaultItem::Note { path, name, .. } => {
                if is_media(name) && out.len() < max {
                    out.push(path.as_str().to_string());
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(tree, &mut out, max);
    out.sort();
    out
}

/// What an embed shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Embedded {
    Image(PathBuf),
    /// A note (its file), and the heading it starts at, if any.
    Note(PathBuf, Option<String>),
    /// Another file: shown as a link.
    File(PathBuf),
}

/// An embed's target without its `|size` (and its `#heading`, returned apart); the size
/// (`|300` or `|300x200`) as a width, if any.
pub fn split_target(target: &str) -> (String, Option<String>, Option<f32>) {
    let (main, size) = match target.rsplit_once('|') {
        Some((m, s)) => {
            (m, s.split('x').next().and_then(|w| w.trim().parse::<f32>().ok()).filter(|w| w.is_finite() && *w > 0.0))
        }
        None => (target, None),
    };
    let (path, heading) = match main.split_once('#') {
        Some((p, h)) => (p, Some(h.trim().to_string())),
        None => (main, None),
    };
    // Markdown images may be percent-encoded (`my%20picture.png`).
    (percent_decode(path.trim()), heading, size.map(|w| w.min(4096.0)))
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        if c == b'%'
            && let (Some(h), Some(l)) = (b.get(i + 1), b.get(i + 2))
            && let (Some(h), Some(l)) = ((*h as char).to_digit(16), (*l as char).to_digit(16))
        {
            out.push(u8::try_from(h * 16 + l).unwrap_or(b'?'));
            i += 3;
            continue;
        }
        out.push(c);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

fn ext_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

fn walk(item: &VaultItem, name: &str, out: &mut Vec<String>) {
    match item {
        VaultItem::Folder { children, .. } => {
            for c in children {
                walk(c, name, out);
            }
        }
        VaultItem::Note { path, name: n, .. } => {
            if n.eq_ignore_ascii_case(name) {
                out.push(path.as_str().to_string());
            }
        }
    }
}

/// The file an embed names, and what it shows. Never outside the vault.
pub fn resolve(s: &Session, target: &str) -> Option<Embedded> {
    let root = s.vault_root.as_ref()?;
    let (path, heading, _) = split_target(target);
    if path.is_empty() {
        return None;
    }
    let kind = |p: PathBuf| {
        let e = ext_of(&p.to_string_lossy());
        if IMAGES.contains(&e.as_str()) {
            Embedded::Image(p)
        } else if e == "md" {
            Embedded::Note(p, heading.clone())
        } else {
            Embedded::File(p)
        }
    };
    let inside = |p: PathBuf| {
        io::vault_relative(root, &p).is_some() && io::exists(&s.access, &p) && !io::is_folder(&s.access, &p)
    };
    // A note named without `.md`.
    if ext_of(&path).is_empty() || !path.contains('.') {
        let note = s.graph.resolve(&path)?;
        return Some(kind(root.join(note.as_str())));
    }
    // From the note's folder, then from the root.
    let here = s.tab.path.as_ref().and_then(|p| p.parent().map(|d| d.join(&path)));
    for p in here.into_iter().chain(std::iter::once(root.join(&path))) {
        if inside(p.clone()) {
            return Some(kind(p));
        }
    }
    // A file name anywhere in the vault: the shortest path.
    let name = path.rsplit('/').next().unwrap_or(&path);
    let tree = io::scan_vault(&s.access, root).ok()?;
    let mut found = Vec::new();
    walk(&tree, name, &mut found);
    found.sort_by_key(|p| (p.len(), p.clone()));
    found.first().map(|p| kind(root.join(p)))
}

/// The bytes of an attachment (for a picture).
pub fn read(s: &Session, p: &std::path::Path) -> Result<Vec<u8>, CmdError> {
    io::read_bytes(&s.access, p, MAX_ATTACHMENT)
}

/// The folder new attachments go to (the setting; `""`: the vault's root; `./`: the open
/// note's folder).
pub fn folder(s: &Session) -> Option<PathBuf> {
    let root = s.vault_root.as_ref()?;
    let f = s.options.attachment_folder.trim();
    if f == "." || f.starts_with("./") {
        let base = s
            .tab
            .path
            .as_ref()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
            .unwrap_or_else(|| root.clone());
        let rest = f.trim_start_matches('.').trim_matches('/');
        return Some(if rest.is_empty() { base } else { base.join(rest) });
    }
    Some(if f.is_empty() { root.clone() } else { root.join(f.trim_matches('/')) })
}
