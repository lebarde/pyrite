//! The pictures of a note full screen (`embed.lightbox`): one at a time over a dark veil, as
//! big as fits without growing past its own size; the arrows (keys or buttons) go from one to
//! the next, Escape, the × or a click beside the picture closes it.

use egui::{Align2, Color32, Key, Modifiers, Rect, Sense, vec2};
use pyrite_engine::Session;
use pyrite_engine::attachments;
use pyrite_i18n::tr;
use serde_json::Value;

/// The share of the window a picture may take, across and down.
const ROOM: (f32, f32) = (0.92, 0.84);
/// The veil over the window.
const VEIL: u8 = 225;

/// The pictures shown, and the one decoded for now.
pub struct Lightbox {
    /// Their paths in the vault.
    pictures: Vec<String>,
    index: usize,
    /// The picture at that index, or why it can't be shown.
    shown: Option<(usize, Result<egui::TextureHandle, String>)>,
}

impl Lightbox {
    /// From `embed.lightbox`'s answer: `pictures`, from `index`.
    pub fn new(answer: &Value) -> Option<Self> {
        let pictures: Vec<String> = answer
            .get("pictures")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str().map(String::from))
            .collect();
        let index = answer.get("index").and_then(Value::as_u64).map_or(0, |i| i as usize);
        (!pictures.is_empty()).then(|| Self { index: index.min(pictures.len() - 1), pictures, shown: None })
    }

    /// The picture shown, as `name  2 / 5`.
    pub fn caption(&self) -> String {
        let path = self.pictures.get(self.index).map_or("", String::as_str);
        let name = path.rsplit('/').next().unwrap_or(path);
        if self.pictures.len() > 1 {
            format!("{name}  {} / {}", self.index + 1, self.pictures.len())
        } else {
            name.into()
        }
    }

    fn step(&mut self, by: isize) {
        let n = self.pictures.len();
        if n > 1 {
            self.index = self.index.saturating_add_signed(by).min(n - 1);
        }
    }

    /// The picture at the index, decoded once.
    fn texture(&mut self, ctx: &egui::Context, s: &Session) -> &Result<egui::TextureHandle, String> {
        let index = self.index;
        if self.shown.as_ref().is_some_and(|(i, _)| *i != index) {
            self.shown = None;
        }
        let path = self.pictures.get(index).map_or("", String::as_str);
        let (_, loaded) = self.shown.get_or_insert_with(|| {
            let loaded = picture(s, path, crate::embeds::MAX_SIDE)
                .map(|img| ctx.load_texture(format!("lightbox:{path}"), img, egui::TextureOptions::LINEAR));
            (index, loaded)
        });
        loaded
    }

    /// Draw it over the window; `false` once closed.
    pub fn show(&mut self, ctx: &egui::Context, s: &Session) -> bool {
        let (left, right, home, end, escape) = ctx.input_mut(|i| {
            let mut key = |k| i.consume_key(Modifiers::NONE, k);
            (key(Key::ArrowLeft), key(Key::ArrowRight), key(Key::Home), key(Key::End), key(Key::Escape))
        });
        if escape {
            return false;
        }
        match (left, right, home, end) {
            (true, ..) => self.step(-1),
            (_, true, ..) => self.step(1),
            (.., true, _) => self.index = 0,
            (.., true) => self.index = self.pictures.len() - 1,
            _ => {}
        }
        let screen = ctx.content_rect();
        let caption = self.caption();
        let many = self.pictures.len() > 1;
        let shown = self.texture(ctx, s).as_ref().map(|t| (t.id(), t.size_vec2())).map_err(Clone::clone);
        let mut open = true;
        let mut step = 0;
        egui::Area::new(egui::Id::new("lightbox")).order(egui::Order::Foreground).fixed_pos(screen.min).show(
            ctx,
            |ui| {
                let (veil, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
                let painter = ui.painter();
                painter.rect_filled(veil, 0.0, Color32::from_black_alpha(VEIL));
                let text = Color32::from_gray(230);
                let font = egui::FontId::proportional(14.0);
                let picture = match &shown {
                    Ok((id, size)) => {
                        let pixels = *size / ctx.pixels_per_point();
                        let fit = (veil.width() * ROOM.0 / pixels.x).min(veil.height() * ROOM.1 / pixels.y).min(1.0);
                        let r = Rect::from_center_size(veil.center(), pixels * fit.max(0.0));
                        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        painter.image(*id, r, uv, Color32::WHITE);
                        r
                    }
                    Err(why) => {
                        painter.text(veil.center(), Align2::CENTER_CENTER, why, font.clone(), text);
                        Rect::from_center_size(veil.center(), vec2(1.0, 1.0))
                    }
                };
                let below = egui::pos2(veil.center().x, (picture.bottom() + veil.bottom()) / 2.0);
                painter.text(below, Align2::CENTER_CENTER, &caption, font, text);
                let button = |ui: &mut egui::Ui, at: Rect, label: &str, hover: &str| {
                    let b = egui::Button::new(egui::RichText::new(label).size(22.0).color(text)).frame(false);
                    ui.put(at, b).on_hover_text(hover).clicked()
                };
                let side = vec2(48.0, 64.0);
                let close = Rect::from_min_size(veil.right_top() + vec2(-side.x - 8.0, 8.0), vec2(side.x, side.x));
                if button(ui, close, "×", tr("Close")) {
                    open = false;
                }
                if many {
                    let back =
                        Rect::from_center_size(egui::pos2(veil.left() + 8.0 + side.x / 2.0, veil.center().y), side);
                    let on =
                        Rect::from_center_size(egui::pos2(veil.right() - 8.0 - side.x / 2.0, veil.center().y), side);
                    if button(ui, back, "‹", tr("Previous picture")) {
                        step = -1;
                    }
                    if button(ui, on, "›", tr("Next picture")) {
                        step = 1;
                    }
                }
                // A click beside the picture closes it.
                if resp.clicked() && resp.interact_pointer_pos().is_some_and(|p| !picture.contains(p)) {
                    open = false;
                }
            },
        );
        self.step(step);
        open
    }
}

/// The picture at `path` in the vault, decoded, its sides at most `max` pixels.
pub fn picture(s: &Session, path: &str, max: u32) -> Result<egui::ColorImage, String> {
    let root = s.vault_root.as_ref().ok_or("no vault is open")?;
    let bytes = attachments::read(s, &root.join(path)).map_err(|e| e.to_string())?;
    crate::embeds::decode(&bytes, max)
}
