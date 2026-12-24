//! The tab bar above each pane: one tab per note open in the pane, the one it shows
//! highlighted, a close button on it and on the hovered tab, New Tab at the end. Thin: a
//! click asks for a command (`workspace.goToTab`, `workspace.closeTab`, `workspace.newTab`);
//! every colour and spacing comes from the theme's `tabbar` nodes.

use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Rect, Sense, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::panes::Pane;
use pyrite_engine::style::{ComputedStyle, Node, State};
use pyrite_i18n::tr;

use crate::look::{Look, button_state, paint_box, tint};

/// The tab bar's node in the style tree.
pub const TABBAR: Node<'static> = Node::new("tabbar");

/// What the tab bar asks the app to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAsk {
    /// Show this tab.
    Activate(usize),
    /// Close this one.
    Close(usize),
    /// Close every other tab.
    CloseOthers(usize),
    /// Open an empty tab.
    New,
    /// Activate this tab, then run a command (split).
    Then(usize, &'static str),
}

/// What a dragged tab can land on, gathered while the frame is drawn, and the drag itself.
#[derive(Default)]
pub struct Drops {
    /// Each tab bar: its pane, where it is, where its tabs are.
    pub bars: Vec<(u64, Rect, Vec<Rect>)>,
    /// Each pane's room under its bar.
    pub bodies: Vec<(u64, Rect)>,
    /// The tab being dragged, by id, with its title.
    pub dragging: Option<(u64, String)>,
    /// It was let go in this frame.
    pub released: bool,
}

/// Where a dragged tab would land.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DropAt {
    /// Among this pane's tabs (`None`: after them).
    Into(u64, Option<usize>),
    /// In a new pane on this side of the pane (`workspace.moveTab`'s `side`).
    Beside(u64, &'static str),
}

/// How far in from a pane's edge a tab still lands beside it, as a part of its size.
const EDGE: f32 = 0.25;

impl Drops {
    /// Follow a tab's drag.
    fn follow(&mut self, resp: &egui::Response, id: u64, title: &str) {
        if resp.dragged() || resp.drag_stopped() {
            self.dragging = Some((id, title.to_string()));
            self.released |= resp.drag_stopped();
        }
    }

    /// Where a tab let go at `pos` lands, and the part of the window to light up.
    pub fn target(&self, pos: egui::Pos2) -> Option<(DropAt, Rect)> {
        for (pane, bar, tabs) in &self.bars {
            if bar.contains(pos) {
                // A right-to-left window's tabs go from the right.
                let rtl = crate::mirror::window();
                let at = tabs.iter().filter(|r| (r.center().x < pos.x) != rtl).count();
                let start = if rtl { bar.right() } else { bar.left() };
                let end = |r: &Rect| if rtl { r.left() } else { r.right() };
                let first = |r: &Rect| if rtl { r.right() } else { r.left() };
                let x = tabs.get(at).map_or_else(|| tabs.last().map_or(start, end), first);
                let mark = Rect::from_x_y_ranges((x - 1.0)..=(x + 1.0), bar.y_range());
                return Some((DropAt::Into(*pane, Some(at)), mark));
            }
        }
        let (pane, r) = self.bodies.iter().find(|(_, r)| r.contains(pos))?;
        let (dx, dy) = ((pos.x - r.left()) / r.width().max(1.0), (pos.y - r.top()) / r.height().max(1.0));
        let (x, y) = (dx.min(1.0 - dx), dy.min(1.0 - dy));
        if x.min(y) >= EDGE {
            return Some((DropAt::Into(*pane, None), *r));
        }
        let c = r.center();
        Some(if x < y {
            if dx < 0.5 {
                (DropAt::Beside(*pane, "left"), Rect::from_min_max(r.min, pos2(c.x, r.bottom())))
            } else {
                (DropAt::Beside(*pane, "right"), Rect::from_min_max(pos2(c.x, r.top()), r.max))
            }
        } else if dy < 0.5 {
            (DropAt::Beside(*pane, "up"), Rect::from_min_max(r.min, pos2(r.right(), c.y)))
        } else {
            (DropAt::Beside(*pane, "down"), Rect::from_min_max(pos2(r.left(), c.y), r.max))
        })
    }
}

/// A pin drawn from the icons (a pinned tab has it instead of its ×).
fn pin(painter: &egui::Painter, r: Rect, c: egui::Color32) {
    crate::icons::paint("pin", painter, r, c);
}

/// What a tab's menu offers, in the bar or on a stack's strip.
fn tab_menu(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    i: usize,
    t: &pyrite_engine::TabInfo,
    stacked: bool,
    ask: &mut Option<TabAsk>,
) {
    crate::menu::title(ui, look, if t.graph.is_some() { "graph" } else { "file-text" }, &t.title);
    ui.separator();
    if crate::menu::command(ui, look, s, "workspace.closeTab", Some(tr("Close"))) {
        *ask = Some(TabAsk::Close(i));
        ui.close();
    }
    if crate::menu::command(ui, look, s, "workspace.closeOtherTabs", Some(tr("Close others"))) {
        *ask = Some(TabAsk::CloseOthers(i));
        ui.close();
    }
    ui.separator();
    let pin_label = if t.pinned { tr("Unpin") } else { tr("Pin") };
    let stack_label = if stacked { tr("Unstack tabs") } else { tr("Stack tabs") };
    for (id, label) in [
        ("workspace.togglePin", pin_label),
        ("workspace.toggleStacked", stack_label),
        ("workspace.splitVertical", tr("Split right")),
        ("workspace.splitHorizontal", tr("Split down")),
    ] {
        if crate::menu::command(ui, look, s, id, Some(label)) {
            *ask = Some(TabAsk::Then(i, id));
            ui.close();
        }
    }
}

/// A stacked tab's strip in `rect`: its name read downward; what it asks for.
pub fn strip(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    rect: Rect,
    id: u64,
    shown: bool,
    drops: &mut Drops,
) -> Option<TabAsk> {
    let tabs = shown_tabs(s);
    let i = tabs.iter().position(|t| t.id == id)?;
    let t = tabs.get(i)?;
    let resp = ui.interact(rect, ui.id().with(("strip", id)), Sense::click_and_drag());
    drops.follow(&resp, id, &t.title);
    let classes: &[&str] = if shown { &["is-active"] } else { &[] };
    let tab = Node::with("tab", classes).state(if resp.hovered() { State::HOVER } else { 0 });
    let style = look.style_of(resp.id, &[TABBAR, tab]);
    paint_box(ui.painter(), rect, &style);
    let fg = tint(style.color, &style);
    let galley = ui.painter().layout_no_wrap(t.title.clone(), look.font(&style), fg);
    // Turned a quarter to the right, around its first corner.
    let at = pos2(rect.center().x + galley.size().y / 2.0, rect.top() + style.padding.left.max(4.0));
    let text = egui::epaint::TextShape::new(at, galley, fg).with_angle(std::f32::consts::FRAC_PI_2);
    ui.painter().with_clip_rect(rect).add(text);
    // The line between strips, in the tab bar's colour.
    let bar = look.style(&[TABBAR]);
    let line = egui::Stroke::new(1.0, tint(bar.border_color.bottom, &bar));
    ui.painter().vline(rect.right(), rect.y_range(), line);
    if t.pinned {
        let side = (rect.width() - 8.0).max(8.0);
        let icon = Rect::from_center_size(pos2(rect.center().x, rect.bottom() - side), vec2(side, side));
        pin(ui.painter(), icon, fg);
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, shown, &t.title));
    let mut ask = None;
    if resp.middle_clicked() {
        ask = Some(TabAsk::Close(i));
    } else if resp.clicked() {
        ask = Some(TabAsk::Activate(i));
    }
    let resp = resp.on_hover_text(&t.title);
    crate::menu::show(egui::Popup::context_menu(&resp), |ui| tab_menu(ui, look, s, i, t, true, &mut ask));
    ask
}

/// The narrowest a tab gets when many are open (the bar clips the rest).
const MIN_TAB: f32 = 28.0;
/// Space between tabs.
const GAP: f32 = 2.0;

/// A cross drawn in code (close).
fn cross(painter: &egui::Painter, r: Rect, c: egui::Color32) {
    let s = crate::stroke(c);
    painter.line_segment([r.left_top(), r.right_bottom()], s);
    painter.line_segment([r.right_top(), r.left_bottom()], s);
}

/// A plus drawn in code (New Tab).
fn plus(painter: &egui::Painter, r: Rect, c: egui::Color32) {
    let s = crate::stroke(c);
    painter.line_segment([pos2(r.left(), r.center().y), pos2(r.right(), r.center().y)], s);
    painter.line_segment([pos2(r.center().x, r.top()), pos2(r.center().x, r.bottom())], s);
}

/// A tab bar's height (the title bar takes it, so the panes' tabs fit in it).
pub fn bar_height(look: &mut Look) -> f32 {
    let bar = look.style(&[TABBAR]);
    let base = look.style(&[TABBAR, Node::new("tab")]);
    let (pad, bw) = (base.padding, base.border_width);
    let tab_h = base.font_size * base.line_height + pad.top + pad.bottom + bw.top + bw.bottom;
    tab_h + bar.padding.top + bar.padding.bottom + bar.border_width.top + bar.border_width.bottom
}

/// Where a tab bar's tabs go: laid out from the left, then turned in a right-to-left window.
struct Row {
    /// The whole bar, and its room for tabs: from `left` on, down from `top`.
    full: Rect,
    left: f32,
    top: f32,
    /// A tab's size: the bar's width shared, within the theme's bounds.
    tab: egui::Vec2,
    /// A tab's room above and below its text.
    pad: f32,
}

impl Row {
    /// The place of the `k`-th tab, before it is turned ([`crate::mirror::turned`]).
    fn tab(&self, k: usize) -> Rect {
        Rect::from_min_size(pos2(self.after(k), self.top), self.tab)
    }

    /// Where the tab after `k` of them starts.
    fn after(&self, k: usize) -> f32 {
        self.left + k as f32 * (self.tab.x + GAP)
    }
}

/// Paint `pane`'s tab bar across `ui`'s width; what the user asked for, if anything (tabs by
/// their place in [`Session::tabs`]), and where its tabs and New Tab button are (the rest of
/// the bar is empty: in the title bar, it moves the window).
pub fn bar(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    pane: &Pane,
    drops: &mut Drops,
) -> (Option<TabAsk>, Option<Rect>) {
    let bar = look.style(&[TABBAR]);
    if bar.hidden {
        return (None, None);
    }
    let base = look.style(&[TABBAR, Node::new("tab")]);
    let (pad, border) = (bar.padding, bar.border_width);
    let bar_h = bar_height(look);
    let tab_h = bar_h - pad.top - pad.bottom - border.top - border.bottom;
    let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), bar_h), Sense::hover());
    paint_box(ui.painter(), full, &bar);
    let left = full.left() + pad.left + border.left;
    let right = full.right() - pad.right - border.right;
    // A stack's tabs are its strips: its bar only keeps New Tab.
    let tabs: Vec<(usize, pyrite_engine::TabInfo)> =
        shown_tabs(s).into_iter().enumerate().filter(|(_, t)| !pane.stacked && pane.tabs.contains(&t.id)).collect();
    let n = tabs.len().max(1) as f32;
    let room = (right - left - tab_h - GAP * n).max(0.0);
    let w = (room / n).min(base.max_width.unwrap_or(200.0)).max(MIN_TAB);
    let row = Row {
        full,
        left,
        top: full.top() + pad.top + border.top,
        tab: vec2(w, tab_h),
        pad: base.padding.top + base.padding.bottom,
    };
    let mut ask = None;
    let mut spots = Vec::with_capacity(tabs.len());
    for (k, (i, t)) in tabs.iter().enumerate() {
        // The tab the pane shows is highlighted in every pane (the focused one has the caret).
        let (rect, resp, asked) = one_tab(ui, look, &row, k, *i, t, t.id == pane.shown);
        drops.follow(&resp, t.id, &t.title);
        spots.push(rect);
        ask = asked.or(ask);
        let title = t.title.clone();
        let resp = resp.on_hover_text(t.path.as_ref().map_or(title, |p| p.display().to_string()));
        crate::menu::show(egui::Popup::context_menu(&resp), |ui| tab_menu(ui, look, s, *i, t, false, &mut ask));
    }
    drops.bars.push((pane.id, full, spots));

    let button = Rect::from_min_size(pos2(row.after(tabs.len()), row.top), vec2(tab_h, tab_h));
    if new_tab_button(ui, look, full, crate::mirror::turned(button, full), pane) {
        // In this pane: it gets the focus first.
        let shown = s.tab_index(pane.shown).filter(|_| pane.shown != s.tab_id());
        ask = Some(shown.map_or(TabAsk::New, |i| TabAsk::Then(i, "workspace.newTab")));
    }
    let used = Rect::from_x_y_ranges(left..=button.right(), full.y_range());
    (ask, Some(crate::mirror::turned(used, full)))
}

/// The `k`-th tab of a bar, `t`, the window's `i`-th: its place, what the pointer does there,
/// and what a click on it or on its cross asks for. `shown`: its pane shows it.
fn one_tab(
    ui: &egui::Ui,
    look: &mut Look,
    row: &Row,
    k: usize,
    i: usize,
    t: &pyrite_engine::TabInfo,
    shown: bool,
) -> (Rect, egui::Response, Option<TabAsk>) {
    let turned = |r: Rect| crate::mirror::turned(r, row.full);
    let ltr = row.tab(k);
    let rect = turned(ltr);
    let id = ui.id().with(("tab", t.id));
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let base = look.style(&[TABBAR, Node::new("tab")]);
    let side = (row.tab.y - row.pad).max(8.0);
    let cross_x = ltr.right() - base.padding.right - side / 2.0;
    let close_ltr = Rect::from_center_size(pos2(cross_x, ltr.center().y), vec2(side, side));
    let close = ui.interact(turned(close_ltr), id.with("close"), Sense::click());
    let hovered = resp.hovered() || close.hovered();
    let classes: &[&str] = if shown { &["is-active"] } else { &[] };
    let tab = Node::with("tab", classes).state(if hovered { State::HOVER } else { 0 });
    let style = look.style_of(id, &[TABBAR, tab]);
    let painter = ui.painter().with_clip_rect(row.full);
    paint_box(&painter, rect, &style);

    let show_close = shown || hovered || t.pinned;
    let from = ltr.left() + style.padding.left + style.border_width.left;
    let to = if show_close { close_ltr.left() - 4.0 } else { ltr.right() - style.padding.right };
    let text = turned(Rect::from_x_y_ranges(from..=to.max(from), rect.y_range()));
    paint_title(&painter, look, &t.title, text, (to - from).max(1.0), &style);
    if show_close {
        let button = Node::new("button").state(button_state(&close, true));
        let b = look.style_of(close.id, &[TABBAR, tab, button]);
        paint_box(&painter, close.rect, &b);
        if t.pinned {
            pin(&painter, close.rect, tint(b.color, &b));
        } else {
            cross(&painter, close.rect.shrink((b.padding.top + 2.0).min(side / 3.0)), tint(b.color, &b));
        }
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, shown, &t.title));
    close.widget_info(|| {
        let label = if t.pinned { tr("Unpin {name}") } else { tr("Close {name}") };
        let label = pyrite_i18n::fill(label, &[("name", &t.title)]);
        egui::WidgetInfo::labeled(egui::WidgetType::Button, show_close, label)
    });

    let ask = if t.pinned && close.clicked() {
        Some(TabAsk::Then(i, "workspace.togglePin"))
    } else if resp.middle_clicked() || close.middle_clicked() || (show_close && close.clicked()) {
        Some(TabAsk::Close(i))
    } else if resp.clicked() || close.clicked() {
        Some(TabAsk::Activate(i))
    } else {
        None
    };
    (rect, resp, ask)
}

/// A tab's title in `room`, on one row, cut with `…` past `width`.
fn paint_title(painter: &egui::Painter, look: &Look, title: &str, room: Rect, width: f32, style: &ComputedStyle) {
    let ink = tint(style.color, style);
    let format = egui::TextFormat { font_id: look.font(style), color: ink, ..Default::default() };
    let mut job = LayoutJob::single_section(title.to_string(), format);
    job.wrap = TextWrapping { max_width: width, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    let galley = painter.layout_job(job);
    let x = if crate::mirror::window() { room.right() - galley.size().x } else { room.left() };
    painter.galley(pos2(x, room.center().y - galley.size().y / 2.0), galley, ink);
}

/// The button after a bar's tabs (`full`: the bar), at `rect`; whether it was clicked.
fn new_tab_button(ui: &egui::Ui, look: &mut Look, full: Rect, rect: Rect, pane: &Pane) -> bool {
    let resp = ui.interact(rect, ui.id().with(("new-tab", pane.id)), Sense::click());
    let b = look.style_of(resp.id, &[TABBAR, Node::new("button").state(button_state(&resp, true))]);
    let painter = ui.painter().with_clip_rect(full);
    paint_box(&painter, rect, &b);
    plus(&painter, rect.shrink((b.padding.top + 4.0).min(rect.height() / 3.0)), tint(b.color, &b));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("New tab")));
    resp.on_hover_text(tr("New Tab (Mod+T)")).clicked()
}

/// The open tabs as the window shows them: the engine's own titles (an empty tab's, the
/// vault's graph's) in the user's language; a note's is its name.
pub(crate) fn shown_tabs(s: &Session) -> Vec<pyrite_engine::TabInfo> {
    let mut tabs = s.tabs();
    for t in &mut tabs {
        if t.title == "New tab" || t.title == "Graph view" {
            t.title = tr(&t.title).to_string();
        }
    }
    tabs
}
