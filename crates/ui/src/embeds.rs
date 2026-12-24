//! Embeds in the editor: `![[picture.png]]` and `![alt](picture.png)` show the picture,
//! `![[Note]]` (or `![[Note#Heading]]`) shows the note's text in a frame, under the line (in
//! place of it when the line holds only embeds and the caret is elsewhere). Thin: the engine
//! finds the file and reads its bytes ([`pyrite_engine::attachments`]); this decodes pictures
//! (the `image` crate) into textures, cached by target until the vault's files change. Frames
//! are styled by `editor > figure` (`.image`, `.note`, `.missing`).

use pyrite_i18n::tr;
use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Galley, Vec2, vec2};
use pyrite_engine::Session;
use pyrite_engine::attachments::{self, Embedded};
use pyrite_engine::media::MediaKind;
use pyrite_engine::remote;
use pyrite_engine::render::inline::{Kind, LinkSpan};
use pyrite_engine::style::{ComputedStyle, Node};

use crate::look::{Look, tint};

/// Largest side of a decoded picture, in pixels (bigger ones are scaled down).
pub(crate) const MAX_SIDE: u32 = 2048;
/// Most embeds shown for one line.
const MAX_PER_LINE: usize = 4;
/// Most lines of an embedded note shown.
const MAX_NOTE_LINES: usize = 24;
/// An embedded PDF page's width in points, rasterized at twice that in pixels (sharp on a
/// high-density screen); a narrower line scales it down.
const PDF_WIDTH: f32 = 700.0;

/// What an embed shows, sized for the line's width.
#[derive(Clone)]
pub enum Shown {
    /// A picture, at this size.
    Image(egui::TextureId, Vec2),
    /// A note's text, laid out, in its frame's style.
    Note(Arc<Galley>, Arc<ComputedStyle>),
    /// A name the vault doesn't have (or a picture that couldn't be read).
    Missing(Arc<Galley>, Arc<ComputedStyle>),
    /// A Mermaid diagram (or why it can't be drawn), within this width.
    Diagram(Arc<crate::mermaid::Drawn>, f32),
    /// An embedded search's notes, within this width.
    Query(Arc<crate::query_block::Results>, f32),
    /// What a module draws: what of it is in view.
    Widget(Arc<crate::widgets::Shot>),
    /// A sound's bar, within this width.
    Sound(Arc<crate::sound::Bar>, f32),
    /// A video's screen and bar, within this width.
    Video(Arc<crate::sound::Bar>, f32),
    /// A picture from the internet not loaded (yet, or not allowed): its address, in its frame.
    Remote(Arc<Galley>, Arc<ComputedStyle>),
}

impl Shown {
    /// The space it takes, frame included.
    pub fn size(&self) -> Vec2 {
        match self {
            Shown::Image(_, s) => *s,
            Shown::Note(g, st) | Shown::Missing(g, st) | Shown::Remote(g, st) => {
                g.size() + vec2(st.padding.left + st.padding.right, st.padding.top + st.padding.bottom)
            }
            Shown::Diagram(d, width) => d.size(*width),
            Shown::Query(q, width) => q.size(*width),
            Shown::Widget(shot) => shot.size,
            Shown::Sound(_, width) => crate::sound::Bar::size(*width),
            Shown::Video(_, width) => crate::sound::video_size(*width),
        }
    }
}

enum Loaded {
    Picture(egui::TextureHandle),
    /// A `.base` file, and the view named after `#`.
    Base(std::path::PathBuf, Option<String>),
    Note(String),
    Missing(String),
    /// A sound file (checked, absolute).
    Sound(std::path::PathBuf),
    /// A video file (checked, absolute).
    Video(std::path::PathBuf),
}

/// A picture from the internet: being fetched (on another thread), shown, or why not.
enum Remote {
    Waiting(std::sync::mpsc::Receiver<Result<egui::ColorImage, String>>),
    Ready(egui::TextureHandle),
    Failed(String),
}

/// Most pictures from the internet kept (fetched or being fetched) at once.
const MAX_REMOTE: usize = 64;

/// Decoded pictures and read notes, by target, for one version of the vault's files.
#[derive(Default)]
pub struct Embeds {
    /// Pictures from the internet never load here, whatever the vault's setting.
    pub offline: bool,
    cache: HashMap<String, Loaded>,
    /// Pictures from the internet, by address (kept when the vault's files change).
    remote: HashMap<String, Remote>,
    /// Embedded bases' rows.
    bases: crate::query_block::Queries,
    version: Option<(u64, u64)>,
}

/// The embeds of a line: (source range, target with its `|size`).
pub fn of_line(text: &str, links: &[LinkSpan]) -> Vec<(std::ops::Range<usize>, String)> {
    links
        .iter()
        .filter(|l| l.kind == Kind::Embed)
        .take(MAX_PER_LINE)
        .map(|l| {
            let raw = text.get(l.range.clone()).unwrap_or("");
            let target = match raw.strip_prefix("![[").and_then(|r| r.strip_suffix("]]")) {
                Some(inner) => inner.to_string(),
                // A Markdown image takes its size from its alt text, `![alt|300](x.png)`.
                None => match pyrite_engine::cmd::pictures::markdown_size(raw) {
                    Some(size) => format!("{}|{size}", l.target),
                    None => l.target.clone(),
                },
            };
            (l.range.clone(), target)
        })
        .collect()
}

/// Whether the line holds nothing but embeds (and spaces).
pub fn only_embeds(text: &str, links: &[LinkSpan]) -> bool {
    let embeds: Vec<_> = links.iter().filter(|l| l.kind == Kind::Embed).collect();
    if embeds.is_empty() {
        return false;
    }
    let mut rest = String::new();
    let mut at = 0;
    for l in &embeds {
        rest.push_str(text.get(at..l.range.start).unwrap_or(""));
        at = l.range.end;
    }
    rest.push_str(text.get(at..).unwrap_or(""));
    rest.trim().is_empty()
}

/// A picture's bytes decoded, its sides at most `max` pixels (scaled down past that).
pub(crate) fn decode(bytes: &[u8], max: u32) -> Result<egui::ColorImage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

impl Embeds {
    fn load(&mut self, ctx: &egui::Context, s: &Session, target: &str) -> Option<&Loaded> {
        let key = target.to_string();
        if !self.cache.contains_key(&key) {
            let name = attachments::split_target(target).0;
            let loaded = match attachments::resolve(s, target) {
                Some(Embedded::Image(p)) => {
                    match attachments::read(s, &p).map_err(|e| e.to_string()).and_then(|b| decode(&b, MAX_SIDE)) {
                        Ok(img) => {
                            Loaded::Picture(ctx.load_texture(format!("embed:{key}"), img, egui::TextureOptions::LINEAR))
                        }
                        Err(e) => Loaded::Missing(format!("{name}: {e}")),
                    }
                }
                Some(Embedded::Note(p, heading)) => match pyrite_engine::io::open_path(&s.access, &p) {
                    Ok((doc, _)) => Loaded::Note(note_text(&doc, heading.as_deref())),
                    Err(e) => Loaded::Missing(e.to_string()),
                },
                Some(Embedded::File(p)) if pyrite_engine::bases::is_base(&p) => {
                    let view = attachments::split_target(target).1.filter(|v| !v.is_empty());
                    Loaded::Base(p, view)
                }
                Some(Embedded::File(p)) if pyrite_engine::media::kind_of(&p) == Some(MediaKind::Pdf) => {
                    let fragment = attachments::split_target(target).1.unwrap_or_default();
                    match pdf_page(s, &p, &fragment) {
                        Ok(img) => {
                            Loaded::Picture(ctx.load_texture(format!("embed:{key}"), img, egui::TextureOptions::LINEAR))
                        }
                        Err(e) => Loaded::Missing(format!("{name}: {e}")),
                    }
                }
                Some(Embedded::File(p)) if pyrite_engine::media::kind_of(&p) == Some(MediaKind::Audio) => {
                    match s.access.check_read(&p) {
                        Ok(file) => Loaded::Sound(file),
                        Err(e) => Loaded::Missing(format!("{name}: {e}")),
                    }
                }
                Some(Embedded::File(p)) if pyrite_engine::media::kind_of(&p) == Some(MediaKind::Video) => {
                    match s.access.check_read(&p) {
                        Ok(file) => Loaded::Video(file),
                        Err(e) => Loaded::Missing(format!("{name}: {e}")),
                    }
                }
                Some(Embedded::File(p)) => Loaded::Missing(pyrite_i18n::fill(
                    tr("{name} (this kind of file isn't shown yet)"),
                    &[("name", &p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default())],
                )),
                None => Loaded::Missing(pyrite_i18n::fill(tr("“{name}” is not in the vault"), &[("name", &name)])),
            };
            self.cache.insert(key.clone(), loaded);
        }
        self.cache.get(&key)
    }

    /// What `target` shows within `width`, in the active note; `None` without a vault.
    pub fn show(&mut self, ui: &egui::Ui, look: &mut Look, s: &Session, target: &str, width: f32) -> Option<Shown> {
        self.show_in(ui, look, s, target, width, s.tab.path.as_deref())
    }

    /// What `target` shows within `width` in the note at `note` (whose consent its pictures
    /// from the internet need); `None` without a vault.
    pub fn show_in(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        target: &str,
        width: f32,
        note: Option<&std::path::Path>,
    ) -> Option<Shown> {
        s.vault_root.as_ref()?;
        if remote::is_remote(target) {
            return Some(self.remote(ui, look, s, !self.offline && s.remote_allowed(note), target, width));
        }
        let version = (s.files_version, s.graph.version());
        if self.version != Some(version) {
            self.version = Some(version);
            self.cache.clear();
        }
        let wanted = attachments::split_target(target).2;
        let ctx = ui.ctx().clone();
        let width = width.max(40.0);
        let layout = |look: &mut Look, classes: &[&str], text: &str| {
            let st = look.style(&[crate::editor::EDITOR, Node::with("figure", classes)]);
            let mut job = LayoutJob::single_section(
                text.to_string(),
                egui::TextFormat { font_id: look.font(&st), color: tint(st.color, &st), ..Default::default() },
            );
            job.wrap = TextWrapping {
                max_width: (width - st.padding.left - st.padding.right).max(20.0),
                ..Default::default()
            };
            (ui.fonts_mut(|f| f.layout_job(job)), st)
        };
        if let Some(Loaded::Base(p, view)) = self.load(&ctx, s, target) {
            let (p, view) = (p.clone(), view.clone());
            let rows = self.bases.base(ui, look, s, crate::query_block::BaseSource::File(&p), view.as_deref(), width);
            return Some(Shown::Query(rows, width));
        }
        Some(match self.load(&ctx, s, target)? {
            Loaded::Base(..) => return None,
            Loaded::Picture(tex) => {
                let [w, h] = tex.size();
                let (w, h) = (w as f32, h as f32);
                let goal = wanted.unwrap_or(w).min(width);
                let scale = if w > 0.0 { goal / w } else { 1.0 };
                Shown::Image(tex.id(), vec2(goal, h * scale))
            }
            Loaded::Note(text) => {
                let text = text.clone();
                let (g, st) = layout(look, &["note"], &text);
                Shown::Note(g, st)
            }
            Loaded::Sound(file) => {
                let file = file.clone();
                Shown::Sound(Arc::new(crate::sound::Bar::new(look, file)), width)
            }
            Loaded::Video(file) => {
                let file = file.clone();
                Shown::Video(Arc::new(crate::sound::Bar::new(look, file)), width)
            }
            Loaded::Missing(why) => {
                let why = why.clone();
                let (g, st) = layout(look, &["missing"], &why);
                Shown::Missing(g, st)
            }
        })
    }
}

impl Embeds {
    /// Pictures from the internet asked for so far.
    #[cfg(test)]
    pub fn fetched(&self) -> usize {
        self.remote.len()
    }

    /// A picture from the internet: its address until it may load and has loaded.
    fn remote(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        allowed: bool,
        target: &str,
        width: f32,
    ) -> Shown {
        let url = remote::address(target).to_string();
        let frame = |look: &mut Look, text: String| {
            let st = look.style(&[crate::editor::EDITOR, Node::with("figure", &["remote"])]);
            let mut job = LayoutJob::single_section(
                text,
                egui::TextFormat { font_id: look.font(&st), color: tint(st.color, &st), ..Default::default() },
            );
            job.wrap = TextWrapping {
                max_width: (width.max(40.0) - st.padding.left - st.padding.right).max(20.0),
                ..Default::default()
            };
            Shown::Remote(ui.fonts_mut(|f| f.layout_job(job)), st)
        };
        if !allowed {
            return frame(look, format!("🌐 {url}"));
        }
        if !self.remote.contains_key(&url) && self.remote.len() >= MAX_REMOTE {
            return frame(look, format!("🌐 {url}"));
        }
        let ctx = ui.ctx().clone();
        let entry = self
            .remote
            .entry(url.clone())
            .or_insert_with(|| Remote::Waiting(fetch(&ctx, &url, s.remote_cache.clone())));
        if let Remote::Waiting(rx) = entry {
            match rx.try_recv() {
                Ok(Ok(img)) => {
                    *entry =
                        Remote::Ready(ctx.load_texture(format!("remote:{url}"), img, egui::TextureOptions::LINEAR));
                }
                Ok(Err(e)) => *entry = Remote::Failed(e),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    *entry = Remote::Failed("the download stopped".into());
                }
            }
        }
        match entry {
            Remote::Ready(tex) => {
                let [w, h] = tex.size();
                let (w, h) = (w as f32, h as f32);
                let goal = attachments::split_target(target).2.unwrap_or(w).min(width.max(40.0));
                let scale = if w > 0.0 { goal / w } else { 1.0 };
                Shown::Image(tex.id(), vec2(goal, h * scale))
            }
            Remote::Waiting(_) => frame(look, pyrite_i18n::fill(tr("Loading {url}…"), &[("url", &url)])),
            Remote::Failed(e) => {
                let e = e.clone();
                frame(look, format!("🌐 {e}"))
            }
        }
    }
}

/// Fetch and decode a picture from the internet on another thread; the window draws again
/// when it is there.
fn fetch(
    ctx: &egui::Context,
    url: &str,
    cache: Option<std::path::PathBuf>,
) -> std::sync::mpsc::Receiver<Result<egui::ColorImage, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (ctx, url) = (ctx.clone(), url.to_string());
    let work = move || {
        let _ = tx.send(remote::fetch(&url, cache.as_deref()).and_then(|b| decode(&b, MAX_SIDE)));
        ctx.request_repaint();
    };
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(work);
    #[cfg(target_arch = "wasm32")]
    work();
    rx
}

/// An embedded PDF's page (`#page=3`, from 1; the first by default), cut to `#height=` points.
fn pdf_page(s: &Session, p: &std::path::Path, fragment: &str) -> Result<egui::ColorImage, String> {
    let (page, height) = pyrite_engine::media::pdf_fragment(fragment);
    let pdf = pyrite_engine::media::read_pdf(&s.access, p)?;
    let page = page.unwrap_or(1).min(pdf.pages()).saturating_sub(1);
    let (w, _) = pdf.page_size(page).ok_or("no such page")?;
    let scale = 2.0 * PDF_WIDTH / w.max(1.0);
    let r = pdf.render(page, scale)?;
    // The page shows `PDF_WIDTH` points wide at two pixels a point: a height in points is twice
    // as many rows.
    let rows = height.map_or(r.height, |h| ((h * 2.0) as u32).min(r.height));
    let rows = rows.max(1) as usize;
    let size = [r.width as usize, rows];
    Ok(egui::ColorImage::from_rgba_premultiplied(size, r.rgba.get(..r.width as usize * 4 * rows).unwrap_or(&r.rgba)))
}

/// The text an embedded note shows: from its heading (to the next one as high), else all of
/// it; at most [`MAX_NOTE_LINES`] lines.
fn note_text(doc: &pyrite_engine::model::Document, heading: Option<&str>) -> String {
    // The lines' text without their Markdown prefixes (`# `, `> `, `- `).
    let mut lines = doc.blocks.iter().map(|b| (b.kind.heading_level(), b.content()));
    let mut out: Vec<&str> = Vec::new();
    if let Some(h) = heading.filter(|h| !h.is_empty()) {
        let mut level = None;
        for (l, text) in lines.by_ref() {
            if level.is_none() {
                if let Some(lv) = l
                    && text.trim().trim_end_matches('#').trim_end().eq_ignore_ascii_case(h)
                {
                    level = Some(lv);
                    out.push(text);
                }
                continue;
            }
            if l.is_some_and(|lv| Some(lv) <= level) {
                break;
            }
            out.push(text);
            if out.len() >= MAX_NOTE_LINES {
                break;
            }
        }
    } else {
        out.extend(lines.map(|(_, t)| t).take(MAX_NOTE_LINES));
    }
    let more = if out.len() >= MAX_NOTE_LINES { "\n…" } else { "" };
    format!("{}{more}", out.join("\n").trim())
}
