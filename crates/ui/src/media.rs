//! A media tab ([`pyrite_engine::media`]): a picture as big as fits (or zoomed, turned, dragged
//! around), a PDF's pages one under the other (rasterized by the engine's `hayro` reader, a few
//! a frame, kept as textures near the pages shown; the bar turns the pages, zooms, turns, finds),
//! a sound or a video as a card that opens it in the system's program. Thin: every change is a
//! `media.*` command; this keeps the textures and the scroll position.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{Color32, Rect, Sense, TextureHandle, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::media::pdf::{OutlineEntry, PageText, PdfFile};
use pyrite_engine::media::{MediaKind, MediaView, Zoom};
use pyrite_engine::style::{ComputedStyle, Node};
use pyrite_i18n::{fill, tr};
use serde_json::{Value, json};

use crate::look::{Look, color, paint_box, tint};

pub const MEDIA: Node<'static> = Node::new("media");
/// Pages rasterized in one frame at most (each takes tens of milliseconds); the rest next frame.
const RENDERS_PER_FRAME: usize = 2;
/// Pages kept as textures: those shown and their neighbours.
const KEPT_PAGES: usize = 12;
/// A page is rasterized again when its scale on screen differs by this factor (resizing the
/// window while fitting doesn't rasterize at every frame).
const SCALE_BUCKET: f32 = 1.15;
/// The margin around a picture or the pages.
const MARGIN: f32 = 16.0;
/// Largest side of a decoded picture, in pixels.
const MAX_SIDE: u32 = 8192;
/// A thumbnail's width in the right sidebar's Outline view.
const THUMB: f32 = 120.0;
/// Thumbnails kept as textures (those far from what shows go beyond).
const KEPT_THUMBS: usize = 60;

/// What the tab asks the window to do.
pub enum MediaAsk {
    Run(&'static str, Value),
}

/// A page's texture and the scale it was rasterized at.
struct PageTex {
    tex: TextureHandle,
    scale: f32,
}

/// How a PDF's pages look: a page, the current one, a place found, the one shown, the text
/// chosen.
struct PageLooks {
    page: Arc<ComputedStyle>,
    current: Arc<ComputedStyle>,
    found: Arc<ComputedStyle>,
    here: Arc<ComputedStyle>,
    chosen: Color32,
}

impl PageLooks {
    fn of(look: &mut Look) -> PageLooks {
        let chosen = look.style(&[MEDIA, Node::new("::selection")]);
        PageLooks {
            page: look.style(&[MEDIA, Node::new("page")]),
            current: look.style(&[MEDIA, Node::with("page", &["is-current"])]),
            found: look.style(&[MEDIA, Node::new("found")]),
            here: look.style(&[MEDIA, Node::with("found", &["is-current"])]),
            chosen: tint(chosen.background, &chosen),
        }
    }
}

/// Text chosen on a PDF's page by dragging: the page, and the letters at each end (indices of
/// its [`PageText`]'s letters).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Chosen {
    page: usize,
    anchor: usize,
    focus: usize,
}

impl Chosen {
    /// The letters chosen, first to last.
    fn range(self) -> std::ops::RangeInclusive<usize> {
        self.anchor.min(self.focus)..=self.anchor.max(self.focus)
    }
}

/// What a media tab keeps between frames, for the file it shows.
#[derive(Default)]
pub struct MediaPane {
    /// The file, the vault's files' version and whether a password opened it: what the rest
    /// was read for.
    key: Option<(PathBuf, u64, bool)>,
    picture: Option<Result<TextureHandle, String>>,
    pdf: Option<Result<PdfFile, String>>,
    sizes: Vec<(f32, f32)>,
    pages: HashMap<usize, PageTex>,
    outline: Vec<OutlineEntry>,
    thumbs: HashMap<usize, TextureHandle>,
    password_field: String,
    /// The view's version the scroll position follows.
    followed: Option<u64>,
    /// A page the scroll reached on its own: the engine is told, the view doesn't jump to it.
    scrolled_to: Option<usize>,
    /// The scroll offset of the last frame: a change the window didn't make is the reader's.
    offset: Option<f32>,
    /// The scale the content is shown at (pixels per point), for a zoom step.
    pub shown_scale: f32,
    page_field: String,
    page_field_for: Option<usize>,
    find_field: String,
    /// The system has a program to hand the file to ([`Session::system_apps`]).
    system_apps: bool,
    /// The pages' text, read when text is first chosen on them.
    texts: HashMap<usize, PageText>,
    /// The text chosen by dragging, if any: Mod+C copies it.
    chosen: Option<Chosen>,
    /// The pages shown in the last frame, and where.
    shown: Vec<(usize, Rect)>,
}

fn quantized(scale: f32) -> f32 {
    let steps = (scale.max(0.01).ln() / SCALE_BUCKET.ln()).ceil();
    SCALE_BUCKET.powf(steps)
}

/// Paint a texture into `rect`, turned clockwise by `turns` quarter turns.
fn paint_turned(painter: &egui::Painter, tex: egui::TextureId, rect: Rect, turns: u8) {
    let mut mesh = egui::Mesh::with_texture(tex);
    // The texture's corners, clockwise from its top left; the rectangle's corners take them
    // shifted by the turns.
    let uv = [pos2(0.0, 0.0), pos2(1.0, 0.0), pos2(1.0, 1.0), pos2(0.0, 1.0)];
    let at = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    for (i, p) in at.iter().enumerate() {
        let from = (i + 4 - usize::from(turns % 4)) % 4;
        let t = uv.get(from).copied().unwrap_or_default();
        mesh.vertices.push(egui::epaint::Vertex { pos: *p, uv: t, color: Color32::WHITE });
    }
    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
    painter.add(egui::Shape::mesh(mesh));
}

fn turned(size: (f32, f32), turns: u8) -> (f32, f32) {
    if turns % 2 == 1 { (size.1, size.0) } else { size }
}

impl MediaPane {
    /// Thumbnails drawn (for tests).
    #[cfg(test)]
    pub fn thumbs_len(&self) -> usize {
        self.thumbs.len()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Vec<MediaAsk> {
        let mut asks = Vec::new();
        self.system_apps = s.system_apps;
        let Some(m) = s.tab.media.as_ref() else { return asks };
        self.load(ui.ctx(), s, m);
        let class = match m.kind {
            MediaKind::Image => "image",
            MediaKind::Pdf => "pdf",
            MediaKind::Audio => "audio",
            MediaKind::Video => "video",
        };
        let root = look.style(&[Node::with("media", &[class])]);
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, color(root.background));
        match m.kind {
            MediaKind::Image | MediaKind::Pdf => {
                let unreadable = matches!(self.picture, Some(Err(_))) || matches!(self.pdf, Some(Err(_)));
                if !unreadable {
                    let outline =
                        s.workspace.right_sidebar && s.workspace.right_view == pyrite_engine::RightView::Outline;
                    self.toolbar(ui, look, m, outline, &mut asks);
                }
                if m.kind == MediaKind::Image {
                    self.picture(ui, look, m, &mut asks);
                } else {
                    self.document(ui, look, m, &mut asks);
                }
            }
            MediaKind::Audio | MediaKind::Video => self.card(ui, look, s, m, &mut asks),
        }
        asks
    }

    /// Read the file again when another one is shown, or the vault's files changed.
    fn load(&mut self, ctx: &egui::Context, s: &Session, m: &MediaView) {
        let key = (m.path.clone(), s.files_version, m.password.is_some());
        if self.key.as_ref() == Some(&key) {
            return;
        }
        let same_file = self.key.as_ref().is_some_and(|k| k.0 == m.path);
        *self = MediaPane { key: Some(key), find_field: m.find.clone(), ..MediaPane::default() };
        if same_file {
            // The same file read again: the scroll stays.
            self.followed = Some(m.version);
        }
        match m.kind {
            MediaKind::Image => {
                let read = pyrite_engine::attachments::read(s, &m.path).map_err(|e| e.to_string());
                self.picture = Some(read.and_then(|b| decode(&b)).map(|img| {
                    ctx.load_texture(format!("media:{}", m.path.display()), img, egui::TextureOptions::LINEAR)
                }));
            }
            MediaKind::Pdf => {
                let read = m.read(&s.access);
                if let Ok(pdf) = &read {
                    self.sizes = (0..pdf.pages()).map(|p| pdf.page_size(p).unwrap_or((595.0, 842.0))).collect();
                    self.outline = pdf.outline();
                }
                self.pdf = Some(read);
            }
            MediaKind::Audio | MediaKind::Video => {}
        }
    }

    /// `outline`: the right sidebar shows the outline (the button's state).
    fn toolbar(&mut self, ui: &mut egui::Ui, look: &mut Look, m: &MediaView, outline: bool, asks: &mut Vec<MediaAsk>) {
        let bar = look.style(&[MEDIA, Node::new("bar")]);
        let button = |ui: &mut egui::Ui, look: &mut Look, icon: &str, label: &str| {
            crate::button::IconButton::new(MEDIA, icon, label, 26.0).show(ui, look).clicked()
        };
        crate::look::frame(&bar).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.style_mut().visuals.override_text_color = Some(tint(bar.color, &bar));
                if m.kind == MediaKind::Pdf && m.pages > 0 {
                    if crate::button::IconButton::new(MEDIA, "sidebar-right", tr("Show Outline and Thumbnails"), 26.0)
                        .on(Some(outline))
                        .show(ui, look)
                        .clicked()
                    {
                        asks.push(MediaAsk::Run("media.showOutline", json!({})));
                    }
                    if button(ui, look, "arrow-left", tr("Previous Page")) {
                        asks.push(MediaAsk::Run("media.previousPage", json!({})));
                    }
                    if self.page_field_for != Some(m.page) {
                        self.page_field = (m.page + 1).to_string();
                        self.page_field_for = Some(m.page);
                    }
                    let field = ui.add(
                        crate::mirror::field(egui::TextEdit::singleline(&mut self.page_field)).desired_width(36.0),
                    );
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        match self.page_field.trim().parse::<usize>() {
                            Ok(p) if p >= 1 && p <= m.pages => {
                                asks.push(MediaAsk::Run("media.goToPage", json!({"page": p})))
                            }
                            _ => self.page_field_for = None,
                        }
                    }
                    ui.label(fill(tr("of {n}"), &[("n", &m.pages)]));
                    if button(ui, look, "arrow-right", tr("Next Page")) {
                        asks.push(MediaAsk::Run("media.nextPage", json!({})));
                    }
                    ui.separator();
                }
                let from = f64::from(self.shown_scale.max(0.01));
                if button(ui, look, "zoom-out", tr("Zoom Out")) {
                    asks.push(MediaAsk::Run("media.zoomOut", json!({"from": from})));
                }
                let percent = format!("{:.0} %", self.shown_scale * 100.0);
                if ui.button(percent).on_hover_text(tr("Actual Size")).clicked() {
                    asks.push(MediaAsk::Run("media.setZoom", json!({"scale": 1})));
                }
                if button(ui, look, "zoom-in", tr("Zoom In")) {
                    asks.push(MediaAsk::Run("media.zoomIn", json!({"from": from})));
                }
                let fitting = m.zoom == Zoom::Fit;
                if crate::button::IconButton::new(MEDIA, "fit", tr("Zoom to Fit"), 26.0)
                    .on(Some(fitting))
                    .show(ui, look)
                    .clicked()
                {
                    asks.push(MediaAsk::Run("media.setZoom", json!({})));
                }
                if button(ui, look, "rotate", tr("Rotate")) {
                    asks.push(MediaAsk::Run("media.rotate", json!({})));
                }
                if m.kind == MediaKind::Pdf && m.pages > 0 && button(ui, look, "copy", tr("Copy Page Text")) {
                    asks.push(MediaAsk::Run("media.copyText", json!({})));
                }
                if m.kind == MediaKind::Pdf && m.pages > 0 {
                    ui.separator();
                    let field = ui.add(
                        crate::mirror::field(egui::TextEdit::singleline(&mut self.find_field))
                            .hint_text(tr("Find in PDF"))
                            .desired_width(160.0),
                    );
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        let back = ui.input(|i| i.modifiers.shift);
                        let same = self.find_field.trim() == m.find && !m.find.is_empty();
                        let ask = match (same, back) {
                            (true, false) => MediaAsk::Run("media.findNext", json!({})),
                            (true, true) => MediaAsk::Run("media.findPrevious", json!({})),
                            (false, _) => MediaAsk::Run("media.find", json!({"text": self.find_field.trim()})),
                        };
                        asks.push(ask);
                        field.request_focus();
                    }
                    if !m.find.is_empty() {
                        let n = m.matches.len();
                        let text = if n == 0 {
                            tr("No results").to_string()
                        } else {
                            fill(tr("{i} of {n}"), &[("i", &(m.found + 1)), ("n", &n)])
                        };
                        ui.label(text);
                        if n > 0 {
                            if button(ui, look, "arrow-up", tr("Find Previous")) {
                                asks.push(MediaAsk::Run("media.findPrevious", json!({})));
                            }
                            if button(ui, look, "arrow-down", tr("Find Next")) {
                                asks.push(MediaAsk::Run("media.findNext", json!({})));
                            }
                        }
                    }
                }
            });
        });
    }

    /// Mod and the wheel, or a pinch: a zoom around the scale shown.
    fn pinch(&self, ui: &egui::Ui, asks: &mut Vec<MediaAsk>) {
        let delta = ui.input(|i| i.zoom_delta());
        if (delta - 1.0).abs() > 0.001 && ui.ui_contains_pointer() {
            let scale = f64::from(self.shown_scale * delta)
                .clamp(pyrite_engine::media::MIN_ZOOM, pyrite_engine::media::MAX_ZOOM);
            asks.push(MediaAsk::Run("media.setZoom", json!({"scale": scale})));
        }
    }

    fn picture(&mut self, ui: &mut egui::Ui, look: &mut Look, m: &MediaView, asks: &mut Vec<MediaAsk>) {
        let tex = match self.picture.as_ref() {
            Some(Ok(t)) => t.clone(),
            Some(Err(e)) => {
                let e = e.clone();
                return self.failed(ui, look, m, &e, asks);
            }
            None => return,
        };
        let [w, h] = tex.size();
        let size = turned((w as f32, h as f32), m.turns);
        let room = ui.available_size() - vec2(MARGIN * 2.0, MARGIN * 2.0);
        let fit = (room.x / size.0.max(1.0)).min(room.y / size.1.max(1.0)).clamp(0.01, 1.0);
        // A pixel of the picture is a point of the screen at 100 %.
        self.shown_scale = match m.zoom {
            Zoom::Fit => fit,
            Zoom::Scale(z) => z as f32,
        };
        self.pinch(ui, asks);
        let shown = vec2(size.0 * self.shown_scale, size.1 * self.shown_scale);
        egui::ScrollArea::both().id_salt(("media", &m.path)).auto_shrink([false, false]).show(ui, |ui| {
            let room = ui.available_size();
            let outer = vec2(
                shown.x.max(room.x - MARGIN * 2.0) + MARGIN * 2.0,
                shown.y.max(room.y - MARGIN * 2.0) + MARGIN * 2.0,
            );
            let (rect, _) = ui.allocate_exact_size(outer, Sense::hover());
            let at = Rect::from_center_size(rect.center(), shown);
            paint_turned(ui.painter(), tex.id(), at, m.turns);
        });
    }

    /// A PDF: its pages (its outline and thumbnails are in the right sidebar: [`Self::outline`]).
    fn document(&mut self, ui: &mut egui::Ui, look: &mut Look, m: &MediaView, asks: &mut Vec<MediaAsk>) {
        let pdf = match self.pdf.as_ref() {
            Some(Ok(p)) => p.clone(),
            Some(Err(e)) => {
                let e = e.clone();
                return self.failed(ui, look, m, &e, asks);
            }
            None => return,
        };
        self.pages_view(ui, look, m, &pdf, asks);
    }

    /// The right sidebar's Outline view on a PDF (as a note's headings there): its outline,
    /// each entry to its page, and a thumbnail of each page. `None` when the open tab isn't a
    /// PDF Pyrite could read.
    pub fn outline(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Vec<MediaAsk>> {
        let m = s.tab.media.as_ref().filter(|m| m.kind == MediaKind::Pdf)?;
        let pdf = match self.pdf.as_ref() {
            Some(Ok(p)) => p.clone(),
            _ => return Some(Vec::new()),
        };
        let mut asks = Vec::new();
        self.sidebar(ui, look, m, &pdf, &mut asks);
        Some(asks)
    }

    /// The outline (each entry leads to its page) and a thumbnail of each page.
    fn sidebar(&mut self, ui: &mut egui::Ui, look: &mut Look, m: &MediaView, pdf: &PdfFile, asks: &mut Vec<MediaAsk>) {
        let page_style = look.style(&[MEDIA, Node::new("page")]);
        let current_style = look.style(&[MEDIA, Node::with("page", &["is-current"])]);
        let text = ui.visuals().text_color();
        let ppp = ui.ctx().pixels_per_point();
        let mut rendered = false;
        let mut seen: Vec<usize> = Vec::new();
        crate::kinetic::show(
            ui,
            egui::ScrollArea::vertical().id_salt(("media-side", &m.path)).auto_shrink([false, false]),
            |ui| {
                ui.add_space(8.0);
                if !self.outline.is_empty() {
                    ui.strong(tr("Outline"));
                    for e in &self.outline {
                        ui.horizontal(|ui| {
                            ui.add_space(8.0 + 12.0 * e.depth.min(8) as f32);
                            let here = e.page == Some(m.page);
                            let title = if e.title.is_empty() { "—" } else { e.title.as_str() };
                            let label =
                                ui.add_enabled(e.page.is_some(), egui::Button::selectable(here, title).truncate());
                            if let (true, Some(p)) = (label.clicked(), e.page) {
                                asks.push(MediaAsk::Run("media.goToPage", json!({"page": p + 1})));
                            }
                        });
                    }
                    ui.add_space(8.0);
                    ui.separator();
                }
                ui.strong(tr("Pages"));
                for (i, size) in self.sizes.iter().enumerate() {
                    let (w, h) = turned(*size, m.turns);
                    let scale = THUMB / w.max(1.0);
                    ui.add_space(6.0);
                    let (row, click) =
                        ui.allocate_exact_size(vec2(ui.available_width(), h * scale + 18.0), Sense::click());
                    let at = Rect::from_min_size(pos2(row.center().x - THUMB / 2.0, row.top()), vec2(THUMB, h * scale));
                    if ui.is_rect_visible(row) {
                        seen.push(i);
                        if let std::collections::hash_map::Entry::Vacant(slot) = self.thumbs.entry(i) {
                            if rendered {
                                ui.ctx().request_repaint();
                            } else if let Ok(r) = pdf.render(i, scale * ppp) {
                                rendered = true;
                                let img = egui::ColorImage::from_rgba_premultiplied(
                                    [r.width as usize, r.height as usize],
                                    &r.rgba,
                                );
                                let tex = ui.ctx().load_texture(
                                    format!("pdf-thumb:{}:{i}", m.path.display()),
                                    img,
                                    egui::TextureOptions::LINEAR,
                                );
                                slot.insert(tex);
                            }
                        }
                        let painter = ui.painter();
                        painter.rect_filled(at, 0.0, Color32::WHITE);
                        if let Some(t) = self.thumbs.get(&i) {
                            paint_turned(painter, t.id(), at, m.turns);
                        }
                        let st = if i == m.page { &current_style } else { &page_style };
                        let mut frame = (**st).clone();
                        frame.background.a = 0;
                        paint_box(painter, at, &frame);
                        painter.text(
                            pos2(row.center().x, at.bottom() + 9.0),
                            egui::Align2::CENTER_CENTER,
                            (i + 1).to_string(),
                            egui::FontId::proportional(11.0),
                            text,
                        );
                    }
                    if click.clicked() {
                        asks.push(MediaAsk::Run("media.goToPage", json!({"page": i + 1})));
                    }
                }
                ui.add_space(8.0);
            },
        );
        if self.thumbs.len() > KEPT_THUMBS {
            let lo = seen.first().copied().unwrap_or(0).saturating_sub(4);
            let hi = seen.last().copied().unwrap_or(0) + 4;
            self.thumbs.retain(|p, _| (lo..=hi).contains(p));
        }
    }

    /// The PDF's pages, one under the other; the page at the view's middle is the current one.
    fn pages_view(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        m: &MediaView,
        pdf: &PdfFile,
        asks: &mut Vec<MediaAsk>,
    ) {
        let looks = PageLooks::of(look);
        let gap = looks.page.margin.bottom.max(4.0);
        let widest = self.sizes.iter().map(|s| turned(*s, m.turns).0).fold(1.0_f32, f32::max);
        let room = ui.available_width() - MARGIN * 2.0;
        let fit = (room / widest).max(0.05);
        self.shown_scale = match m.zoom {
            Zoom::Fit => fit,
            Zoom::Scale(z) => z as f32,
        };
        self.pinch(ui, asks);
        let scale = self.shown_scale;
        // Each page's top, from the top of the pages.
        let mut tops = Vec::with_capacity(self.sizes.len());
        let mut y = MARGIN;
        for s in &self.sizes {
            tops.push(y);
            y += turned(*s, m.turns).1 * scale + gap;
        }
        let total = vec2(widest * scale + MARGIN * 2.0, y + MARGIN);
        let mut area = egui::ScrollArea::both().id_salt(("media", &m.path)).auto_shrink([false, false]);
        let mut jumped = false;
        if self.followed != Some(m.version) {
            self.followed = Some(m.version);
            if self.scrolled_to.take() != Some(m.page)
                && let Some(top) = tops.get(m.page)
            {
                area = area.vertical_scroll_offset((top - MARGIN).max(0.0));
                jumped = true;
            }
        }
        let ppp = ui.ctx().pixels_per_point();
        let mut rendered = 0;
        let mut wanted: Vec<usize> = Vec::new();
        // Text is chosen by dragging with a mouse; a finger drags the pages along.
        let choosing = !look.finger;
        let out = area.show_viewport(ui, |ui, viewport| {
            let width = total.x.max(ui.available_width());
            let sense = if choosing { Sense::click_and_drag() } else { Sense::hover() };
            let (rect, resp) = ui.allocate_exact_size(vec2(width, total.y), sense);
            let mut shown: Vec<(usize, Rect)> = Vec::new();
            let painter = ui.painter().clone();
            let painter = &painter;
            for i in 0..self.sizes.len() {
                let size = self.sizes.get(i).copied().unwrap_or_default();
                let (w, h) = turned(size, m.turns);
                let top = tops.get(i).copied().unwrap_or(0.0);
                let local = Rect::from_min_size(pos2((width - w * scale) / 2.0, top), vec2(w * scale, h * scale));
                if local.bottom() < viewport.top() - 200.0 || local.top() > viewport.bottom() + 200.0 {
                    continue;
                }
                wanted.push(i);
                let at = local.translate(rect.min.to_vec2());
                painter.rect_filled(at, 0.0, Color32::WHITE);
                self.rasterize(ui.ctx(), pdf, m, i, quantized(scale * ppp), &mut rendered);
                if let Some(p) = self.pages.get(&i) {
                    paint_turned(painter, p.tex.id(), at, m.turns);
                }
                self.paint_over(painter, &looks, m, i, at, scale);
                shown.push((i, at));
            }
            if choosing {
                self.choose(ui, &resp, &shown, pdf, m.turns, scale);
            }
            self.shown = shown;
            viewport
        });
        // Textures far from what shows go.
        if self.pages.len() > KEPT_PAGES {
            let lo = wanted.first().copied().unwrap_or(0).saturating_sub(2);
            let hi = wanted.last().copied().unwrap_or(0) + 2;
            self.pages.retain(|p, _| (lo..=hi).contains(p));
        }
        // Scrolled by the reader: the page at the middle of the view is the current one.
        let offset = out.state.offset.y;
        let moved = self.offset.is_some_and(|o| (o - offset).abs() > 0.5);
        self.offset = Some(offset);
        let middle = out.inner.center().y;
        let at = tops.iter().rposition(|t| *t <= middle).unwrap_or(0);
        if moved && !jumped && at != m.page {
            self.scrolled_to = Some(at);
            asks.push(MediaAsk::Run("media.goToPage", json!({"page": at + 1})));
        }
    }

    /// Page `i` rasterized at `goal` pixels a point, unless it is already or this frame made
    /// enough (`rendered` of [`RENDERS_PER_FRAME`]): then the next frame does it.
    fn rasterize(
        &mut self,
        ctx: &egui::Context,
        pdf: &PdfFile,
        m: &MediaView,
        i: usize,
        goal: f32,
        rendered: &mut usize,
    ) {
        let stale = self.pages.get(&i).is_none_or(|p| (p.scale - goal).abs() > f32::EPSILON);
        if !stale {
            return;
        }
        if *rendered >= RENDERS_PER_FRAME {
            ctx.request_repaint();
            return;
        }
        *rendered += 1;
        if let Ok(r) = pdf.render(i, goal) {
            let img = egui::ColorImage::from_rgba_premultiplied([r.width as usize, r.height as usize], &r.rgba);
            let tex = ctx.load_texture(format!("pdf:{}:{i}", m.path.display()), img, egui::TextureOptions::LINEAR);
            self.pages.insert(i, PageTex { tex, scale: goal });
        }
    }

    /// Over page `i`, shown at `at`: its frame (the current page's apart), the places found on
    /// it, the text chosen on it.
    fn paint_over(&self, painter: &egui::Painter, looks: &PageLooks, m: &MediaView, i: usize, at: Rect, scale: f32) {
        let size = self.sizes.get(i).copied().unwrap_or_default();
        let st = if i == m.page { &looks.current } else { &looks.page };
        let mut frame = (**st).clone();
        frame.background.a = 0;
        paint_box(painter, at, &frame);
        for (n, (_, r)) in m.matches.iter().enumerate().filter(|(_, (p, _))| *p == i) {
            let st = if n == m.found { &looks.here } else { &looks.found };
            paint_box(painter, on_screen(*r, size, m.turns, at, scale), st);
        }
        if let (Some(c), Some(text)) = (self.chosen.filter(|c| c.page == i), self.texts.get(&i)) {
            for l in text.letters.iter().skip(*c.range().start()).take(c.range().count()) {
                if l.rect != [0.0; 4] {
                    painter.rect_filled(on_screen(l.rect, size, m.turns, at, scale), 0.0, looks.chosen);
                }
            }
        }
    }

    /// Choosing text by dragging over a page (as in Obsidian's PDF view): a press puts one end
    /// at the letter under the pointer (or the nearest), the drag moves the other end on that
    /// page; a click elsewhere lets it go. Mod+C copies it. The pointer is a text cursor over
    /// the pages.
    fn choose(
        &mut self,
        ui: &egui::Ui,
        resp: &egui::Response,
        shown: &[(usize, Rect)],
        pdf: &PdfFile,
        turns: u8,
        scale: f32,
    ) {
        let pointer = resp.interact_pointer_pos().or_else(|| resp.hover_pos());
        let over = pointer.and_then(|p| shown.iter().find(|(_, r)| r.contains(p)).copied());
        if over.is_some() && resp.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
        }
        if resp.drag_started() || resp.clicked() {
            self.chosen = None;
            // A drag starts once the pointer has moved a little: from where it was pressed.
            let origin = ui.input(|i| i.pointer.press_origin()).or(pointer);
            let on = origin.and_then(|p| shown.iter().find(|(_, r)| r.contains(p)).copied());
            if let (Some(p), Some((page, at))) = (origin, on)
                && resp.drag_started()
                && let Some(i) = self.letter_at(pdf, page, p, at, turns, scale)
            {
                self.chosen = Some(Chosen { page, anchor: i, focus: i });
            }
        } else if resp.dragged()
            && let (Some(p), Some(c)) = (pointer, self.chosen)
            && let Some((_, at)) = shown.iter().find(|(i, _)| *i == c.page)
            && let Some(i) = self.letter_at(pdf, c.page, p, *at, turns, scale)
        {
            self.chosen = Some(Chosen { focus: i, ..c });
        }
        let copy = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if copy && let Some(text) = self.chosen_text() {
            ui.ctx().copy_text(text);
        }
    }

    /// The letter of `page` (shown at `at`) under `p`, or the nearest one; its text is read
    /// the first time.
    fn letter_at(
        &mut self,
        pdf: &PdfFile,
        page: usize,
        p: egui::Pos2,
        at: Rect,
        turns: u8,
        scale: f32,
    ) -> Option<usize> {
        let size = *self.sizes.get(page)?;
        let text = match self.texts.entry(page) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(pdf.text(page).unwrap_or_default()),
        };
        let distance = |r: Rect| {
            let dx = (r.left() - p.x).max(p.x - r.right()).max(0.0);
            let dy = (r.top() - p.y).max(p.y - r.bottom()).max(0.0);
            // A letter on the pointer's line is nearer than one above or under it.
            dx + dy * 4.0
        };
        text.letters
            .iter()
            .enumerate()
            .filter(|(_, l)| l.rect != [0.0; 4])
            .map(|(i, l)| (i, distance(on_screen(l.rect, size, turns, at, scale))))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// The pages shown in the last frame, and where.
    #[cfg(test)]
    pub(crate) fn shown_pages(&self) -> &[(usize, Rect)] {
        &self.shown
    }

    /// The text chosen, if any.
    pub(crate) fn chosen_text(&self) -> Option<String> {
        let c = self.chosen?;
        let text = self.texts.get(&c.page)?;
        let chosen: String =
            text.letters.iter().skip(*c.range().start()).take(c.range().count()).map(|l| l.text.as_str()).collect();
        (!chosen.trim().is_empty()).then_some(chosen)
    }

    /// A file it can't show: why, and a way to open it elsewhere.
    fn failed(&mut self, ui: &mut egui::Ui, look: &mut Look, m: &MediaView, why: &str, asks: &mut Vec<MediaAsk>) {
        use pyrite_engine::media::pdf;
        let st = look.style(&[MEDIA, Node::with("group", &["error"])]);
        // A wrong password tried since: that's the reason now.
        let why = m.error.as_deref().filter(|e| *e == pdf::WRONG_PASSWORD).unwrap_or(why);
        ui.add_space(MARGIN * 2.0);
        ui.vertical_centered(|ui| {
            ui.colored_label(tint(st.color, &st), reason(why));
            ui.add_space(8.0);
            if why == pdf::PROTECTED || why == pdf::WRONG_PASSWORD {
                let field = ui.add(
                    crate::mirror::field(egui::TextEdit::singleline(&mut self.password_field))
                        .password(true)
                        .hint_text(tr("Password"))
                        .desired_width(200.0),
                );
                let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button(tr("Unlock PDF")).clicked() || entered) && !self.password_field.is_empty() {
                    let password = std::mem::take(&mut self.password_field);
                    asks.push(MediaAsk::Run("media.unlock", json!({"password": password})));
                }
                ui.add_space(8.0);
            }
            if self.system_apps && ui.button(tr("Open in Default App")).clicked() {
                asks.push(MediaAsk::Run("file.openInDefaultApp", json!({"path": m.path})));
            }
        });
    }

    /// A sound or a video: what it is, and its bar to play it (a video's screen over it).
    fn card(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session, m: &MediaView, asks: &mut Vec<MediaAsk>) {
        let st = look.style(&[MEDIA]);
        let name = m.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (icon, what) =
            if m.kind == MediaKind::Audio { ("music", tr("Sound file")) } else { ("film", tr("Video file")) };
        ui.add_space(MARGIN * 3.0);
        ui.vertical_centered(|ui| {
            // A video shows itself.
            if m.kind == MediaKind::Audio {
                let (r, _) = ui.allocate_exact_size(vec2(48.0, 48.0), Sense::hover());
                crate::icons::paint(icon, ui.painter(), r, tint(st.color, &st));
                ui.add_space(8.0);
            }
            ui.heading(&name);
            ui.label(format!("{what} · {}", size_text(m.bytes)));
            ui.add_space(8.0);
            if m.kind == MediaKind::Audio {
                let bar = crate::sound::Bar::new(look, m.path.clone());
                let size = crate::sound::Bar::size(ui.available_width() - 2.0 * MARGIN);
                let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                bar.paint(ui.painter(), r, &s.sound);
                if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.clicked())
                    && let Some(params) = bar.click(r, &s.sound, p, &crate::sound::relative(s, &m.path))
                {
                    asks.push(MediaAsk::Run("embed.audio", params));
                }
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("Play or Pause Sound"))
                });
            } else {
                let bar = crate::sound::Bar::new(look, m.path.clone());
                let size = crate::sound::video_size(ui.available_width() - 2.0 * MARGIN);
                let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                crate::sound::paint_video(&bar, ui.painter(), r, &s.sound);
                if let Some(p) = resp.interact_pointer_pos().filter(|_| resp.clicked())
                    && let Some(params) =
                        crate::sound::click_video(&bar, r, &s.sound, p, &crate::sound::relative(s, &m.path))
                {
                    asks.push(MediaAsk::Run("embed.video", params));
                }
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("Play or Pause Video"))
                });
            }
            ui.add_space(8.0);
            if self.system_apps && ui.button(tr("Open in Default App")).clicked() {
                asks.push(MediaAsk::Run("file.openInDefaultApp", json!({"path": m.path})));
            }
        });
    }
}

/// Why a file can't be shown, in the interface's language.
pub fn reason(why: &str) -> String {
    use pyrite_engine::media::pdf;
    match why {
        pdf::NOT_A_PDF => tr("This file isn't a PDF Pyrite can read.").to_string(),
        pdf::PROTECTED => tr("This PDF is protected by a password.").to_string(),
        pdf::WRONG_PASSWORD => tr("This password doesn't open this PDF.").to_string(),
        pdf::NO_PAGES => tr("This PDF has no pages.").to_string(),
        pdf::UNREADABLE => tr("This PDF couldn't be read.").to_string(),
        other => fill(tr("This file can't be shown: {why}"), &[("why", &other)]),
    }
}

/// A box on an upright page of `size`, where it is once the page is turned.
fn turn_box(r: Rect, size: (f32, f32), turns: u8) -> Rect {
    let (w, h) = size;
    let map = |p: egui::Pos2| match turns % 4 {
        1 => pos2(h - p.y, p.x),
        2 => pos2(w - p.x, h - p.y),
        3 => pos2(p.y, w - p.x),
        _ => p,
    };
    Rect::from_two_pos(map(r.min), map(r.max))
}

/// A box of a page (points from its top left corner) on the screen, the page turned `turns`
/// times and shown at `at`, `scale` pixels a point.
fn on_screen(r: [f32; 4], size: (f32, f32), turns: u8, at: Rect, scale: f32) -> Rect {
    let b = turn_box(Rect::from_min_max(pos2(r[0], r[1]), pos2(r[2], r[3])), size, turns);
    Rect::from_min_max(at.min + b.min.to_vec2() * scale, at.min + b.max.to_vec2() * scale)
}

/// A size in bytes as people read it.
pub fn size_text(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        fill(tr("{n} B"), &[("n", &bytes)])
    } else if b < KB * KB {
        fill(tr("{n} KB"), &[("n", &format!("{:.1}", b / KB))])
    } else if b < KB * KB * KB {
        fill(tr("{n} MB"), &[("n", &format!("{:.1}", b / KB / KB))])
    } else {
        fill(tr("{n} GB"), &[("n", &format!("{:.1}", b / KB / KB / KB))])
    }
}

fn decode(bytes: &[u8]) -> Result<egui::ColorImage, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let img = if img.width() > MAX_SIDE || img.height() > MAX_SIDE { img.thumbnail(MAX_SIDE, MAX_SIDE) } else { img };
    let rgba = img.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Ok(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}
