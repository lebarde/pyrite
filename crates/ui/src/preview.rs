//! Page preview: the note a link leads to, in a popover, read but not opened. The pointer
//! resting on a link for [`OPEN_AFTER`] opens it; it stays while the pointer is on the link or
//! on it, and leaves [`CLOSE_AFTER`] after the pointer left, the time to go from one to the
//! other. A click in it opens the note. `link.preview` from the keyboard shows the link under
//! the caret, until Escape, a key or a click.
//!
//! What is hovered is told by whoever draws it, a line of the note or a row of a panel, with
//! [`hovering`]: it goes through egui's per-frame data, so that no panel carries the popover's
//! state. The popover paints with an [`Editor`] of its own, in Reading view: all a note can
//! show, it shows.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::model::Document;
use pyrite_engine::style::Node;
use pyrite_i18n::{fill, tr};
use serde_json::{Value, json};

use crate::editor::{Action, Editor, View};
use crate::look::{self, Look};

/// Seconds the pointer rests on a link before its preview opens: long enough for a pointer
/// passing over the link not to open it.
const OPEN_AFTER: f64 = 0.35;
/// Seconds it stays once the pointer left, the time to reach it from the link.
const CLOSE_AFTER: f64 = 0.3;
/// Its largest size: a column of text, a dozen lines; a short note takes less height.
const MAX_SIZE: Vec2 = vec2(460.0, 320.0);
/// Its smallest height, before its text was measured.
const MIN_HEIGHT: f32 = 48.0;
/// The gap between what it shows and the link it comes from.
const GAP: f32 = 6.0;
/// The tab id of its text (the id of its scroll position): no tab has it.
const PREVIEW_TAB: u64 = u64::MAX;

/// The key of what is hovered in egui's data.
const HOVERED: &str = "preview-hovered";

/// The theme's node for it.
const POPOVER: Node<'static> = Node::new("popover");

/// What is under the pointer this frame.
#[derive(Clone)]
struct Hovered {
    target: String,
    /// What the popover keeps clear of.
    rect: Rect,
    /// Where (one of [`pyrite_engine::cmd::preview::SOURCES`]): Settings › Page preview says
    /// whether Mod must be held there.
    source: &'static str,
    /// Mod is held.
    held: bool,
}

/// Tell the preview that the pointer is on a link to `target`, drawn at `rect`, in `source`
/// (`editor`, `reading`, `files`…): where the settings want Mod held, only while it is (what is
/// hovered on the way to somewhere else: a note being edited, the rows of a panel).
pub fn hovering(ctx: &egui::Context, target: String, rect: Rect, source: &'static str) {
    let (held, pressing) = ctx.input(|i| (i.modifiers.command, i.pointer.any_down()));
    if !pressing {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new(HOVERED), Hovered { target, rect, source, held }));
    }
}

/// A preview on screen.
struct Open {
    target: String,
    anchor: Rect,
    doc: Document,
    editor: Editor,
    /// The height its text took at the last frame.
    height: f32,
    /// Where it was painted last.
    #[cfg_attr(not(test), allow(dead_code))]
    painted: Rect,
    /// Opened from the keyboard: the pointer has nothing to do with it.
    sticky: bool,
}

/// The popover's state.
#[derive(Default)]
pub struct Preview {
    /// What the pointer rests on, and since when.
    waiting: Option<(Hovered, f64)>,
    open: Option<Open>,
    /// When the pointer was last on the link or the popover.
    last_over: f64,
}

/// What it shows for an answer of `link.preview`; `None` for a web page, which it doesn't.
fn text_of(answer: &Value) -> Option<String> {
    let field = |k: &str| answer.get(k).and_then(Value::as_str).unwrap_or("");
    match field("kind") {
        // (A note's last line break would show as an empty line.)
        "note" => Some(field("text").trim_end().to_string()),
        // Reading view shows a file the way a note embeds it.
        "image" | "file" => Some(format!("![[{}]]", field("path"))),
        "missing" => Some(fill(tr("“{name}” is not in the vault"), &[("name", &field("target"))])),
        _ => None,
    }
}

/// Where a popover of `size` goes: under `anchor`, or above it when there is more room there,
/// and always on screen.
fn place(anchor: Rect, size: Vec2, screen: Rect) -> Pos2 {
    let below = screen.bottom() - anchor.bottom();
    let above = anchor.top() - screen.top();
    let top = if size.y + GAP <= below || below >= above { anchor.bottom() + GAP } else { anchor.top() - GAP - size.y };
    let max = (screen.max - size).max(screen.min);
    pos2(anchor.left().clamp(screen.left(), max.x), top.clamp(screen.top(), max.y))
}

/// The height free under `anchor` or above it, the larger: a popover no taller never covers
/// the link, which a Mod+click would then miss.
fn room_beside(anchor: Rect, screen: Rect) -> f32 {
    (screen.bottom() - anchor.bottom()).max(anchor.top() - screen.top()) - GAP
}

impl Preview {
    /// What it shows and where it was painted.
    #[cfg(test)]
    pub fn shown(&self) -> Option<(&str, Rect)> {
        self.open.as_ref().map(|o| (o.target.as_str(), o.painted))
    }

    /// Show an answer of `link.preview`, keeping clear of `anchor`.
    fn show(&mut self, answer: &Value, anchor: Rect, sticky: bool) {
        let target = answer.get("target").and_then(Value::as_str).unwrap_or("").to_string();
        let doc = text_of(answer).and_then(|t| Document::from_text(&t).ok());
        self.open = doc.map(|doc| Open {
            target,
            anchor,
            doc,
            editor: Editor::default(),
            height: MAX_SIZE.y,
            painted: Rect::NOTHING,
            sticky,
        });
    }

    /// `link.preview` was run from the keyboard or the palette: show its answer by the caret.
    pub fn show_at_caret(&mut self, answer: &Value, caret: Option<Pos2>) {
        let around = Rect::from_center_size(caret.unwrap_or(Pos2::ZERO), Vec2::splat(GAP * 3.0));
        self.show(answer, around, true);
    }

    /// Follow what the pointer rests on, open or close the popover, paint it. What it asks
    /// for: to follow its link, in a new tab or not.
    pub fn frame(&mut self, ctx: &egui::Context, look: &mut Look, s: &mut Session, now: f64) -> Option<(String, bool)> {
        let hovered = ctx.data_mut(|d| {
            let id = egui::Id::new(HOVERED);
            let found = d.get_temp::<Hovered>(id);
            d.remove::<Hovered>(id);
            found
        });
        let hovered = hovered.filter(|h| h.held || !pyrite_engine::cmd::preview::needs_mod(s, h.source));
        self.wait(ctx, s, hovered.clone(), now);
        let (over, followed) = self.paint(ctx, look, s);
        let on_link = hovered.is_some_and(|h| self.open.as_ref().is_some_and(|o| o.target == h.target));
        if over || on_link {
            self.last_over = now;
        }
        let closing = self.closes(ctx, over, now);
        if closing || followed.is_some() {
            self.open = None;
        }
        followed
    }

    /// Start, go on or give up waiting on what the pointer rests on.
    fn wait(&mut self, ctx: &egui::Context, s: &mut Session, hovered: Option<Hovered>, now: f64) {
        let shown = self.open.as_ref().map(|o| o.target.as_str());
        let Some(h) = hovered.filter(|h| Some(h.target.as_str()) != shown) else {
            self.waiting = None;
            return;
        };
        let since = match self.waiting.take() {
            Some((same, since)) if same.target == h.target => since,
            _ => now,
        };
        if now - since >= OPEN_AFTER {
            if let Ok(answer) = s.run("link.preview", &json!({"target": h.target})) {
                self.show(&answer, h.rect, false);
            }
            self.last_over = now;
            ctx.request_repaint();
        } else {
            self.waiting = Some((h, since));
            ctx.request_repaint_after_secs((OPEN_AFTER - (now - since)) as f32);
        }
    }

    /// Whether it should close this frame.
    fn closes(&self, ctx: &egui::Context, over: bool, now: f64) -> bool {
        let Some(open) = &self.open else { return false };
        let (key, click) = ctx.input(|i| {
            let key =
                i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. } | egui::Event::Text(_)));
            (key, i.pointer.any_pressed())
        });
        if key || (click && !over) {
            return true;
        }
        if open.sticky {
            return false;
        }
        let gone = now - self.last_over;
        if gone < CLOSE_AFTER {
            ctx.request_repaint_after_secs((CLOSE_AFTER - gone) as f32);
        }
        gone >= CLOSE_AFTER
    }

    /// Paint it: whether the pointer is on it, and the link to follow if it was clicked.
    fn paint(&mut self, ctx: &egui::Context, look: &mut Look, s: &Session) -> (bool, Option<(String, bool)>) {
        let Some(open) = &mut self.open else { return (false, None) };
        let style = look.style(&[POPOVER]);
        let frame = look::frame(&style);
        let screen = ctx.content_rect();
        let margin = frame.total_margin().sum();
        let room = (screen.size() - margin).max(vec2(MIN_HEIGHT, MIN_HEIGHT));
        let height = open.height.clamp(MIN_HEIGHT, MAX_SIZE.y).min(room_beside(open.anchor, screen) - margin.y);
        let size = vec2(MAX_SIZE.x, height.max(MIN_HEIGHT)).min(room);
        let at = place(open.anchor, size + margin, screen);
        let mut asked = None;
        let area = egui::Area::new(egui::Id::new("page-preview")).order(egui::Order::Foreground).fixed_pos(at).show(
            ctx,
            |ui| {
                frame.show(ui, |ui| {
                    ui.set_min_size(size);
                    ui.set_max_size(size);
                    let view = View {
                        doc: &open.doc,
                        sel: pyrite_engine::Selection::default(),
                        others: &[],
                        tab: PREVIEW_TAB,
                        active: false,
                        title: None,
                        path: None,
                        preview: true,
                        links: false,
                    };
                    asked = open.editor.show_view(ui, look, s, view);
                });
            },
        );
        look::paint_borders(&ctx.layer_painter(area.response.layer_id), area.response.rect, &style);
        open.painted = area.response.rect;
        let height = open.editor.content_height();
        if (height - open.height).abs() > 1.0 {
            open.height = height;
            ctx.request_discard("the page preview changed height");
        }
        let over = ctx.pointer_latest_pos().is_some_and(|p| area.response.rect.contains(p));
        let new_tab = ctx.input(|i| i.modifiers.command || i.pointer.button_released(egui::PointerButton::Middle));
        let followed = (asked == Some(Action::Focus)).then(|| (open.target.clone(), new_tab));
        (over, followed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_under_the_link_or_above_and_stays_on_screen() {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(900.0, 600.0));
        let size = vec2(460.0, 300.0);
        let link = |x: f32, y: f32| Rect::from_min_size(pos2(x, y), vec2(60.0, 20.0));
        assert_eq!(place(link(100.0, 100.0), size, screen), pos2(100.0, 120.0 + GAP));
        assert_eq!(place(link(100.0, 500.0), size, screen), pos2(100.0, 500.0 - GAP - 300.0), "above");
        assert_eq!(place(link(800.0, 100.0), size, screen).x, 440.0, "kept on screen");
        let tiny = Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0));
        assert_eq!(place(link(50.0, 50.0), size, tiny).x, 0.0, "larger than the window");
    }

    #[test]
    fn what_each_kind_of_link_shows() {
        let text = |a: Value| text_of(&a);
        assert_eq!(text(json!({"kind": "note", "text": "# A"})).as_deref(), Some("# A"));
        assert_eq!(text(json!({"kind": "image", "path": "p/a.png"})).as_deref(), Some("![[p/a.png]]"));
        assert!(text(json!({"kind": "missing", "target": "Z"})).is_some_and(|t| t.contains('Z')));
        assert_eq!(text(json!({"kind": "web"})), None);
    }
}
