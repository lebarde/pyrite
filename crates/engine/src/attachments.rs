//! Attachments: the vault's files that aren't notes (images, PDFs…), embedded with
//! `![[picture.png]]` or `![alt](picture.png)`. [`resolve`] finds the file an embed names (a
//! path from the vault's root, from the note's folder, or a file name anywhere in the vault,
//! the shortest path first); `file.addAttachment` copies a file into the attachments folder
//! (Settings › Files and links) and embeds it.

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
    let found = tree.notes().filter(|p| is_media(p.file_name())).take(max);
    let mut out: Vec<String> = found.map(|p| p.as_str().to_string()).collect();
    out.sort();
    out
}

/// What an embed shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Embedded {
    /// A picture, at this path.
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
    pyrite_model::split_extension(name).1.to_ascii_lowercase()
}

/// The file an embed of the open note names, and what it shows. Never outside the vault.
pub fn resolve(s: &Session, target: &str) -> Option<Embedded> {
    resolve_from(s, s.tab.path.as_deref(), target)
}

/// The file an embed in the note at `source` names (from its folder first).
pub fn resolve_from(s: &Session, source: Option<&std::path::Path>, target: &str) -> Option<Embedded> {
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
    let here = source.and_then(|p| p.parent().map(|d| d.join(&path)));
    for p in here.into_iter().chain(std::iter::once(root.join(&path))) {
        if inside(p.clone()) {
            return Some(kind(p));
        }
    }
    // A file name anywhere in the vault: the shortest path.
    let name = path.rsplit('/').next().unwrap_or(&path);
    let tree = io::scan_vault(&s.access, root).ok()?;
    let found = tree.notes().filter(|p| p.file_name().eq_ignore_ascii_case(name));
    let shortest = found.min_by_key(|p| (p.as_str().len(), p.as_str()))?;
    Some(kind(root.join(shortest.as_str())))
}

/// The bytes of an attachment (for a picture).
pub fn read(s: &Session, p: &std::path::Path) -> Result<Vec<u8>, CmdError> {
    io::read_bytes(&s.access, p, MAX_ATTACHMENT)
}

/// The folder new attachments go to (the setting; `""`: the vault's root; `./`: the open
/// note's folder).
pub fn folder(s: &Session) -> Option<PathBuf> {
    use crate::options::AttachmentLocation;
    let root = s.vault_root.as_ref()?;
    // The open note's folder (the root for a note without a file).
    let base = || {
        s.tab.path.as_ref().and_then(|p| p.parent().map(std::path::Path::to_path_buf)).unwrap_or_else(|| root.clone())
    };
    Some(match s.options.attachment_location() {
        (AttachmentLocation::Root, _) => root.clone(),
        (AttachmentLocation::Current, _) => base(),
        (AttachmentLocation::Subfolder, name) => base().join(name),
        (AttachmentLocation::Folder, folder) => root.join(folder),
    })
}
