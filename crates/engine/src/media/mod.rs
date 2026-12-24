//! Media in a tab: a picture, a PDF, a sound or a video opened from the vault shows in a tab of
//! its own, as in Obsidian. The tab keeps what it shows ([`MediaView`]): the file, its kind, the
//! page of a PDF, the zoom, and a text searched in the PDF. A window draws it (it decodes the
//! picture, or rasterizes the pages with [`pdf::PdfFile`]); the commands are in `cmd::media`.
//!
//! What plays, and where it is, is not the tab's: a sound started in a note goes on when its tab
//! opens ([`crate::sound`]).

pub mod pdf;

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::{CmdError, FileAccess, io};

/// Smallest and largest zoom (1 = a pixel of the picture, or a point of the PDF, per point of
/// the screen).
pub const MIN_ZOOM: f64 = 0.1;
/// The closest, times the real size.
pub const MAX_ZOOM: f64 = 8.0;
/// A zoom step: in or out by this factor.
pub const ZOOM_STEP: f64 = 1.25;

/// What a media file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    /// A picture.
    Image,
    /// A PDF.
    Pdf,
    /// A sound.
    Audio,
    /// A video.
    Video,
}

/// Obsidian's lists of the files it shows (Settings › Files and links, "Detect all file
/// extensions" aside).
pub const AUDIO: &[&str] = &["mp3", "wav", "m4a", "3gp", "flac", "ogg", "oga", "opus", "webm"];
/// The videos', the same way.
pub const VIDEO: &[&str] = &["mp4", "webm", "ogv", "mov", "mkv"];

/// The kind of a file, by its extension; `None` for what isn't media. A `.webm` is a video.
pub fn kind_of(p: &Path) -> Option<MediaKind> {
    let ext = p.extension()?.to_str()?.to_ascii_lowercase();
    if crate::attachments::IMAGES.contains(&ext.as_str()) {
        Some(MediaKind::Image)
    } else if ext == "pdf" {
        Some(MediaKind::Pdf)
    } else if VIDEO.contains(&ext.as_str()) {
        Some(MediaKind::Video)
    } else if AUDIO.contains(&ext.as_str()) {
        Some(MediaKind::Audio)
    } else {
        None
    }
}

/// How big the picture or the page is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", tag = "mode", content = "value")]
pub enum Zoom {
    /// As wide as the tab (a picture: as big as fits, never more than its size).
    #[default]
    Fit,
    /// This many pixels per point.
    Scale(f64),
}

impl Zoom {
    /// The zoom a step in (`in_`) or out leads to, from the scale shown `now`.
    pub fn stepped(now: f64, in_: bool) -> Zoom {
        let next = if in_ { now * ZOOM_STEP } else { now / ZOOM_STEP };
        Zoom::Scale(next.clamp(MIN_ZOOM, MAX_ZOOM))
    }
}

/// A PDF's password, kept in memory for the tab's life: never shown, saved or written in logs.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    /// Keep a password.
    pub fn new(p: impl Into<String>) -> Password {
        Password(p.into())
    }

    /// The password itself, to open the file with it. Named so that each use is seen in a review.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password(…)")
    }
}

/// A media file open in a tab.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaView {
    /// Its file.
    pub path: PathBuf,
    /// What it is.
    pub kind: MediaKind,
    /// Its size in bytes.
    pub bytes: u64,
    /// A PDF's page shown, from 0.
    pub page: usize,
    /// A PDF's pages (0 until read, or when it can't be).
    pub pages: usize,
    /// Why a PDF can't be read.
    pub error: Option<String>,
    /// How close it is seen.
    pub zoom: Zoom,
    /// Turned clockwise by this many quarter turns.
    pub turns: u8,
    /// A text searched in the PDF, and the place of the match shown (from 0, through the pages).
    pub find: String,
    /// Which match is shown.
    pub found: usize,
    /// Each place it is: the page (from 0) and the box, in points from the page's corner.
    pub matches: Vec<(usize, [f32; 4])>,
    /// The password that opened a protected PDF (`media.unlock`).
    pub password: Option<Password>,
    /// Bumped by every change a window follows (the page to scroll to).
    pub version: u64,
}

impl MediaView {
    /// Open the file at `path`. A PDF that can't be read opens with its error.
    pub fn open(access: &FileAccess, path: &Path) -> Result<MediaView, CmdError> {
        let canon = access.check_read(path)?;
        let kind = kind_of(&canon).ok_or_else(|| {
            CmdError::Params(format!("{} isn't a picture, a PDF, a sound or a video", canon.display()))
        })?;
        let bytes = io::file_len(access, &canon)?;
        let mut view = MediaView {
            path: canon,
            kind,
            bytes,
            page: 0,
            pages: 0,
            error: None,
            zoom: Zoom::Fit,
            turns: 0,
            find: String::new(),
            found: 0,
            matches: Vec::new(),
            password: None,
            version: 0,
        };
        if kind == MediaKind::Pdf {
            match read_pdf(access, &view.path) {
                Ok(f) => view.pages = f.pages(),
                Err(e) => view.error = Some(e),
            }
        }
        Ok(view)
    }

    /// Its PDF, read (with its password, if one opened it).
    pub fn read(&self, access: &FileAccess) -> Result<pdf::PdfFile, String> {
        read_pdf_with(access, &self.path, self.password.as_ref().map_or("", Password::expose))
    }

    /// Something changed: whoever shows it must look again.
    pub fn bump(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    /// The page shown, moved to `page` (kept within the PDF).
    pub fn go_to(&mut self, page: usize) {
        self.page = page.min(self.pages.saturating_sub(1));
        self.bump();
    }
}

/// A PDF of the vault (or any file the session may read), read.
pub fn read_pdf(access: &FileAccess, path: &Path) -> Result<pdf::PdfFile, String> {
    read_pdf_with(access, path, "")
}

/// The same, with a password ("" for none).
pub fn read_pdf_with(access: &FileAccess, path: &Path, password: &str) -> Result<pdf::PdfFile, String> {
    let bytes = io::read_bytes(access, path, pdf::MAX_BYTES).map_err(|e| e.to_string())?;
    pdf::PdfFile::read_with(bytes, password)
}

/// An embed's `#page=3&height=400` (Obsidian's): the page (from 1) and the height in points.
pub fn pdf_fragment(fragment: &str) -> (Option<usize>, Option<f32>) {
    let (mut page, mut height) = (None, None);
    for part in fragment.split('&') {
        match part.split_once('=') {
            Some(("page", v)) => page = v.trim().parse::<usize>().ok().filter(|p| *p > 0),
            Some(("height", v)) => height = v.trim().parse::<f32>().ok().filter(|h| h.is_finite() && *h > 0.0),
            _ => {}
        }
    }
    (page, height)
}
