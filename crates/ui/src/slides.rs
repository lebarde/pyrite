//! A note presented (`slides.*`): the slide the session holds, over the whole window, as
//! Reading view shows it, enlarged to fill the window (the slide is laid out on a page of
//! [`PAGE`] and that page scaled up, so a slide looks the same in any window). Its keys are
//! the slides commands' (`Binding`s: the arrows, Space, Home, End, Escape); the buttons at its
//! foot do the same.

use egui::emath::TSTransform;
use egui::{Align2, Rect, Sense, Vec2, vec2};
use pyrite_engine::Session;
use pyrite_engine::cmd::slides::Presentation;
use pyrite_engine::model::Document;
use pyrite_i18n::tr;
use serde_json::{Value, json};

use crate::editor::{EDITOR, Editor, View};
use crate::keys::shortcut_name;
use crate::look::{self, Look};

/// The page a slide is laid out on, in points: scaled up (never down) to the window.
const PAGE: Vec2 = vec2(560.0, 350.0);
/// The most a page is enlarged.
const MAX_SCALE: f32 = 4.0;
/// The tab id of its text's scroll position: no tab has it.
const SLIDE_TAB: u64 = u64::MAX - 1;
/// Room kept around the slide's text, on the page.
const MARGIN: f32 = 32.0;
/// The height of the buttons' row at the foot.
const FOOT: f32 = 40.0;

/// The slide shown: which, its document, and the editor that paints it.
#[derive(Default)]
pub struct SlideView {
    shown: Option<(usize, String)>,
    doc: Document,
    editor: Editor,
}

impl SlideView {
    /// The document of the slide shown now, made again when the slide changed.
    fn follow(&mut self, p: &Presentation) {
        let key = (p.index, p.slide().to_string());
        if self.shown.as_ref() != Some(&key) {
            self.doc = Document::from_text(p.slide()).unwrap_or_default();
            self.editor = Editor::default();
            self.shown = Some(key);
        }
    }

    /// Paint the slide over the window; the command its buttons ask for.
    pub fn show(&mut self, ctx: &egui::Context, look: &mut Look, s: &Session) -> Option<(&'static str, Value)> {
        let p = s.presentation.as_ref()?;
        self.follow(p);
        let screen = ctx.content_rect();
        // The window's own background, the note's.
        let back = look::color(look.style(&[]).background);
        let page = vec2(screen.width(), (screen.height() - FOOT).max(1.0));
        let scale = (page.x / PAGE.x).min(page.y / PAGE.y).clamp(1.0, MAX_SCALE);
        let mut asked = None;
        egui::Area::new(egui::Id::new("slides")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(rect, 0.0, back);
            asked = foot(ui, rect, look, p);
        });
        // The page, laid out at its own size and scaled up, centred above the foot.
        let size = page / scale;
        let offset = screen.min.to_vec2() + (page - size * scale) / 2.0;
        let id = egui::Id::new("slide-page");
        let area = egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(egui::Pos2::ZERO).show(ctx, |ui| {
            let inner = Rect::from_min_size(egui::Pos2::ZERO, size).shrink(MARGIN);
            // A short slide sits in the middle of the page; a long one starts at its top and
            // scrolls.
            let height = self.editor.content_height().min(inner.height());
            let top = inner.top() + ((inner.height() - height) / 2.0).max(0.0);
            let text = Rect::from_min_max(egui::pos2(inner.left(), top), inner.max);
            ui.scope_builder(egui::UiBuilder::new().max_rect(text), |ui| {
                ui.set_clip_rect(text);
                let view = View {
                    doc: &self.doc,
                    sel: pyrite_engine::Selection::default(),
                    others: &[],
                    tab: SLIDE_TAB,
                    active: false,
                    title: None,
                    path: None,
                    preview: true,
                    links: false,
                };
                self.editor.show_view(ui, look, s, view);
            });
        });
        ctx.set_transform_layer(area.response.layer_id, TSTransform::new(offset, scale));
        asked
    }
}

/// The buttons at the foot: previous, the slide's number, next, end.
fn foot(ui: &mut egui::Ui, screen: Rect, look: &mut Look, p: &Presentation) -> Option<(&'static str, Value)> {
    let style = look.style(&[EDITOR]);
    let color = look::color(style.color);
    let row = Rect::from_min_max(egui::pos2(screen.left(), screen.bottom() - FOOT), screen.max);
    let number = format!("{} / {}", p.index.saturating_add(1), p.slides.len());
    ui.painter().text(row.center(), Align2::CENTER_CENTER, number, look.font(&style), color);
    let side = vec2(FOOT, FOOT);
    let at = |dx: f32| Rect::from_center_size(egui::pos2(row.center().x + dx, row.center().y), side);
    let button = |ui: &mut egui::Ui, r: Rect, label: &str, hover: &str| {
        let b = egui::Button::new(egui::RichText::new(label).size(20.0).color(color)).frame(false);
        let resp = ui.put(r, b);
        // Named for what it does, not for its sign.
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, hover));
        resp.on_hover_text(hover).clicked()
    };
    let mut asked = None;
    if button(ui, at(-FOOT * 1.5), "‹", tr("Previous Slide")) {
        asked = Some(("slides.previous", json!({})));
    }
    if button(ui, at(FOOT * 1.5), "›", tr("Next Slide")) {
        asked = Some(("slides.next", json!({})));
    }
    let close = Rect::from_min_size(screen.right_top() + vec2(-FOOT - 8.0, 8.0), side);
    if button(ui, close, "×", tr("End Presentation")) {
        asked = Some(("slides.stop", json!({})));
    }
    asked
}

/// The commands the keys pressed this frame run while a slide shows (`slides.*`'s bindings);
/// other keys do nothing.
pub fn keys(ctx: &egui::Context, s: &Session) -> Vec<(&'static str, Value)> {
    let events = ctx.input(|i| i.events.clone());
    events
        .iter()
        .filter_map(|e| match e {
            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                s.bound_key(&shortcut_name(*key, modifiers.command, modifiers.shift, modifiers.alt))
            }
            _ => None,
        })
        .collect()
}
