//! The conversation as it shows: a note in Reading view (`chat/written.rs` writes it), and the
//! lines the chat draws over those kept for them.

use std::collections::BTreeSet;

use pyrite_engine::Session;
use pyrite_engine::model::Document;
use pyrite_engine::style::{ComputedStyle, Node, State};
use pyrite_harness::Record;
use pyrite_i18n::tr;
use serde_json::json;

use super::follow::last_length;
use super::written::{self, Drawn, Fold, Kind, written};
use crate::editor::{Action, Editor, View};
use crate::look::{Look, color};
use crate::shell::{Ask, BACKLINKS};

/// The id of the conversation's scroll position: no tab has it (nor the page preview).
const CHAT_TAB: u64 = u64::MAX - 1;

/// The conversation as a note in Reading view, and the lines the chat draws over it.
#[derive(Default)]
pub(super) struct Page {
    /// What `doc` was made of: the records, the last one's length, whether a turn is under way.
    key: Option<(usize, usize, bool)>,
    pub(super) doc: Document,
    pub(super) editor: Editor,
    /// The lines the chat draws, as `doc` keeps them, in their order.
    drawn: Vec<Drawn>,
    /// The line kept for what shows the model at work.
    pub(super) waiting: Option<usize>,
    /// What the person unfolded.
    open: BTreeSet<Fold>,
    /// A fold changed at the last frame.
    folded_now: bool,
    /// When the turn under way began, in the window's time.
    began: Option<f64>,
}

impl Page {
    /// `doing`: what the model does, while it says nothing.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        records: &[Record],
        doing: Option<&str>,
    ) -> Option<Ask> {
        let busy = s.chat.busy;
        // Records are only added, and the last one grows; a new conversation has fewer.
        let key = Some((records.len(), last_length(records), busy));
        if self.key.is_some_and(|(n, ..)| records.len() < n) {
            self.open.clear();
        }
        if self.key != key {
            self.key = key;
            let written = written(records, &self.open, busy);
            self.doc = Document::from_text(&written.text).unwrap_or_default();
            (self.drawn, self.waiting) = (written.drawn, written.waiting);
        }
        let now = ui.input(|i| i.time);
        self.began = busy.then(|| self.began.unwrap_or(now));
        if records.is_empty() {
            return None;
        }
        // What is said stays in view, unless the person scrolled back; what they unfold
        // shows where they clicked.
        self.editor.follows_end = !std::mem::take(&mut self.folded_now);
        // Whatever the vault's setting: a note the model read could have it send, in a
        // picture's address, what is in another.
        self.editor.keep_offline();
        let view = View {
            doc: &self.doc,
            sel: Default::default(),
            others: &[],
            tab: CHAT_TAB,
            active: false,
            title: None,
            path: None,
            preview: true,
            links: true,
        };
        let area = ui.available_rect_before_wrap();
        let action = self.editor.show_view(ui, look, s, view);
        match self.draw_lines(ui, look, area) {
            Some(Clicked::Fold(fold)) => {
                if !self.open.remove(&fold) {
                    self.open.insert(fold);
                }
                self.key = None;
                self.folded_now = true;
                ui.ctx().request_repaint();
            }
            Some(Clicked::PutBack(id)) => return Some(Ask::Run("chat.putBack", json!({"id": id}))),
            Some(Clicked::Review) => return Some(Ask::Run("chat.review", json!({}))),
            None => {}
        }
        let elapsed = self.began.map(|began| now - began);
        self.waiting(ui, look, area, doing, elapsed);
        match action? {
            Action::FollowLink(at, new_tab) => {
                let block = self.doc.block(at.block)?;
                let (target, external) = pyrite_engine::cmd::links::link_in(s, block, at.off, None)?;
                if external {
                    let url = pyrite_engine::cmd::links::web_address(&target);
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                    return None;
                }
                Some(Ask::Run("link.followLink", json!({"target": target, "newTab": new_tab})))
            }
            _ => None,
        }
    }

    /// The lines the chat draws over those kept for them, those in view: the model's steps, a
    /// click on which shows or hides what they hold (the fold clicked comes back), and what
    /// each turn cost, in full when hovered. The theme styles them (`.chat-steps`,
    /// `.chat-step`, `.chat-spent`).
    fn draw_lines(&self, ui: &mut egui::Ui, look: &mut Look, area: egui::Rect) -> Option<Clicked> {
        let painter = ui.painter_at(area);
        let mut clicked = None;
        for (block, line) in self.editor.frames() {
            let Ok(at) = self.drawn.binary_search_by_key(&block, |d| d.line) else { continue };
            let Some(drawn) = self.drawn.get(at) else { continue };
            let rect = line.intersect(area);
            if !rect.is_positive() {
                continue;
            }
            match &drawn.kind {
                Kind::Fold { fold, open, failed } => {
                    let id = egui::Id::new(("chat-fold", *fold));
                    let resp = ui.interact(rect, id, egui::Sense::click());
                    let state = if resp.hovered() { State::HOVER } else { 0 };
                    let classes: &[&str] = match (fold, failed) {
                        (Fold::Steps(_), _) => &["chat-steps"],
                        (Fold::Step(_), false) => &["chat-step"],
                        (Fold::Step(_), true) => &["chat-step", "is-failed"],
                    };
                    let node = Node::with("div", classes).state(state);
                    let style = look.style_of(id, &[BACKLINKS, node]);
                    let chevron =
                        look.style_of(id.with("fold"), &[BACKLINKS, node, Node::with("span", &["chat-fold"])]);
                    let icon = match (open, crate::mirror::window()) {
                        (true, _) => "chevron-down",
                        (false, false) => "chevron-right",
                        (false, true) => "chevron-left",
                    };
                    paint_line(&painter, look, line, &style, &drawn.text, Some((icon, &chevron)));
                    let label = drawn.text.as_str();
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(egui::WidgetType::CollapsingHeader, true, *open, label)
                    });
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        clicked = Some(Clicked::Fold(*fold));
                    }
                }
                Kind::Change { id, may, back } => {
                    let style = look.style(&[BACKLINKS, Node::with("div", &["chat-change"])]);
                    let button = (*may && !*back).then(|| put_back_button(ui, look, &painter, line, area, id));
                    // What changed, in the room the button leaves.
                    let mut room = line;
                    match &button {
                        Some(b) if crate::mirror::window() => room.set_left(b.rect.right()),
                        Some(b) => room.set_right(b.rect.left()),
                        None => {}
                    }
                    paint_line(&painter, look, room, &style, &drawn.text, None);
                    if button.is_some_and(|b| b.clicked()) {
                        clicked = Some(Clicked::PutBack(id.clone()));
                    }
                }
                Kind::Proposed => {
                    let id = egui::Id::new(("chat-proposed", drawn.line));
                    let resp = ui.interact(rect, id, egui::Sense::click());
                    let style = look.style(&[BACKLINKS, Node::with("div", &["chat-change"])]);
                    paint_line(&painter, look, line, &style, &drawn.text, None);
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &drawn.text));
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        clicked = Some(Clicked::Review);
                    }
                }
                Kind::Spent { more } => {
                    let resp = ui.interact(rect, egui::Id::new(("chat-spent", drawn.line)), egui::Sense::hover());
                    let style = look.style(&[BACKLINKS, Node::with("div", &["chat-spent"])]);
                    paint_line(&painter, look, line, &style, &drawn.text, None);
                    resp.on_hover_text(more);
                }
            }
        }
        clicked
    }

    /// While the model works, where its next words will come: an icon, what the model is
    /// doing (`doing`) and, past a second, how long the turn has taken. The theme draws and
    /// moves them (`.chat-waiting`, its icon chosen by `--chat-waiting-icon`).
    fn waiting(&self, ui: &egui::Ui, look: &mut Look, area: egui::Rect, doing: Option<&str>, elapsed: Option<f64>) {
        let Some(line) = self.waiting.and_then(|block| self.editor.line_frame(block)) else { return };
        let id = egui::Id::new("chat-waiting");
        let root = Node::with("div", &["chat-waiting"]);
        let chosen = look.style(&[BACKLINKS, root]).var("--chat-waiting-icon").unwrap_or_default();
        let name = match chosen.trim() {
            name @ ("wait-crystal" | "wait-ring" | "wait-dots") => name,
            _ => "wait-star",
        };
        let classes = ["chat-waiting-icon", name];
        let icon = look.style_of(id.with("icon"), &[BACKLINKS, root, Node::with("span", &classes)]);
        let painter = ui.painter_at(area);
        let size = icon.font_size;
        let rtl = crate::mirror::window();
        let x = if rtl { line.right() - size / 2.0 } else { line.left() + size / 2.0 };
        let at = egui::Rect::from_center_size(egui::pos2(x, line.center().y), egui::Vec2::splat(size));
        crate::icons::paint_styled(name, &painter, at, &icon);
        // Then the words, each half the icon's size after the last.
        let mut end = if rtl { at.left() } else { at.right() };
        let mut say = |class: &'static str, text: &str| {
            let style = look.style_of(id.with(class), &[BACKLINKS, root, Node::with("span", &[class])]);
            let galley =
                painter.layout_no_wrap(text.to_string(), look.font(&style), crate::look::tint(style.color, &style));
            let gap = size / 2.0;
            let left = if rtl { end - gap - galley.size().x } else { end + gap };
            end = if rtl { left } else { left + galley.size().x };
            let top = line.center().y - galley.size().y / 2.0;
            painter.galley(egui::pos2(left, top), galley, egui::Color32::PLACEHOLDER);
        };
        if let Some(doing) = doing {
            say("chat-waiting-label", doing);
        }
        let elapsed = elapsed.and_then(|e| std::time::Duration::try_from_secs_f64(e).ok());
        if let Some(elapsed) = elapsed.filter(|e| e.as_secs() >= 1) {
            say("chat-waiting-time", &written::duration(elapsed));
            // The next second, whatever the theme moves.
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
    }
}

/// "Put back", at the end of the line of the change `id` made (`.chat-put-back`).
fn put_back_button(
    ui: &mut egui::Ui,
    look: &mut Look,
    painter: &egui::Painter,
    line: egui::Rect,
    area: egui::Rect,
    id: &str,
) -> egui::Response {
    let key = egui::Id::new(("chat-put-back", id));
    let path =
        |state| [BACKLINKS, Node::with("div", &["chat-change"]), Node::with("span", &["chat-put-back"]).state(state)];
    let text = tr("Put back");
    let rest = look.style(&path(0));
    let size = painter.layout_no_wrap(text.to_string(), look.font(&rest), color(rest.color)).size();
    let x = if crate::mirror::window() { line.left() + 4.0 } else { line.right() - size.x - 4.0 };
    let at = egui::pos2(x, line.center().y - size.y / 2.0);
    let resp = ui.interact(egui::Rect::from_min_size(at, size).expand(4.0).intersect(area), key, egui::Sense::click());
    let style = look.style_of(key, &path(if resp.hovered() { State::HOVER } else { 0 }));
    painter.galley(
        at,
        painter.layout_no_wrap(text.to_string(), look.font(&style), color(style.color)),
        egui::Color32::PLACEHOLDER,
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// What was clicked among the lines the chat draws.
enum Clicked {
    Fold(Fold),
    /// "Put back", on the line of this call's change.
    PutBack(String),
    /// A change proposed.
    Review,
}

/// What the model is doing, said beside the icon that shows it at work: nothing once it speaks.
pub(super) fn doing(records: &[Record]) -> Option<&'static str> {
    match records.last() {
        Some(Record::Assistant(_)) => None,
        Some(Record::Thought(_)) => Some(tr("Thinking…")),
        // Nothing came yet of the call to the model: it is loaded, or waits for its turn, or
        // reads what it is given.
        _ => Some(tr("Waiting for the model…")),
    }
}

/// A line of text the chat draws in a line kept for it, in its style (its padding, font and
/// colour), cut to the room there is; then an icon after it, if any.
fn paint_line(
    painter: &egui::Painter,
    look: &mut Look,
    line: egui::Rect,
    style: &ComputedStyle,
    text: &str,
    icon: Option<(&str, &ComputedStyle)>,
) {
    let inset = crate::look::inset(style);
    let size = icon.map_or(0.0, |(_, s)| s.font_size);
    let gap = size / 3.0;
    let room = (line.width() - inset.sum().x - size - gap).max(0.0);
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_string(),
        look.font(style),
        crate::look::tint(style.color, style),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let galley = painter.layout_job(job);
    let (width, rtl, y) = (galley.size().x, crate::mirror::window(), line.center().y);
    let start = if rtl { line.right() - f32::from(inset.left) - width } else { line.left() + f32::from(inset.left) };
    painter.galley(egui::pos2(start, y - galley.size().y / 2.0), galley, egui::Color32::PLACEHOLDER);
    if let Some((name, icon)) = icon {
        let x = if rtl { start - gap - size / 2.0 } else { start + width + gap + size / 2.0 };
        let at = egui::Rect::from_center_size(egui::pos2(x, y), egui::Vec2::splat(size));
        crate::icons::paint_styled(name, painter, at, icon);
    }
}
