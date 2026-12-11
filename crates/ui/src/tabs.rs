//! The tab bar above each pane: one tab per note open in the pane, the one it shows
//! highlighted, a close button on it and on the hovered tab, New Tab at the end. Thin: a
//! click asks for a command (`workspace.goToTab`, `workspace.closeTab`, `workspace.newTab`);
//! every colour and spacing comes from the theme's `tabbar` nodes.

use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Rect, Sense, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::panes::Pane;
use pyrite_engine::style::{Node, State};
use pyrite_i18n::tr;

use crate::look::{Look, button_state, paint_box, tint};

pub const TABBAR: Node<'static> = Node::new("tabbar");

/// What the tab bar asks the app to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabAsk {
    Activate(usize),
    Close(usize),
    CloseOthers(usize),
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
    let (pad, bw) = (base.padding, base.border_width);
    let tab_h = base.font_size * base.line_height + pad.top + pad.bottom + bw.top + bw.bottom;
    let bar_h = tab_h + bar.padding.top + bar.padding.bottom + bar.border_width.top + bar.border_width.bottom;
    let (full, _) = ui.allocate_exact_size(vec2(ui.available_width(), bar_h), Sense::hover());
    paint_box(ui.painter(), full, &bar);
    let painter = ui.painter().with_clip_rect(full);
    let left = full.left() + bar.padding.left + bar.border_width.left;
    let right = full.right() - bar.padding.right - bar.border_width.right;
    let top = full.top() + bar.padding.top + bar.border_width.top;
    // Laid out from the left, then turned in a right-to-left window: its tabs from the right.
    let rtl = crate::mirror::window();
    let flip = |r: Rect| {
        if rtl {
            Rect::from_x_y_ranges(
                (full.left() + full.right() - r.right())..=(full.left() + full.right() - r.left()),
                r.y_range(),
            )
        } else {
            r
        }
    };

    // A stack's tabs are its strips: its bar only keeps New Tab.
    let tabs: Vec<(usize, pyrite_engine::TabInfo)> =
        shown_tabs(s).into_iter().enumerate().filter(|(_, t)| !pane.stacked && pane.tabs.contains(&t.id)).collect();
    let n = tabs.len().max(1) as f32;
    let room = (right - left - tab_h - GAP * n).max(0.0);
    let w = (room / n).min(base.max_width.unwrap_or(200.0)).max(MIN_TAB);
    let mut ask = None;
    let mut x = left;
    let mut spots = Vec::with_capacity(tabs.len());
    for (i, t) in &tabs {
        let i = *i;
        // The tab the pane shows is highlighted in every pane (the focused one has the caret).
        let shown = t.id == pane.shown;
        let ltr = Rect::from_min_size(pos2(x, top), vec2(w, tab_h));
        let rect = flip(ltr);
        x += w + GAP;
        spots.push(rect);
        let id = ui.id().with(("tab", t.id));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        drops.follow(&resp, t.id, &t.title);
        let side = (tab_h - pad.top - pad.bottom).max(8.0);
        let close_ltr =
            Rect::from_center_size(pos2(ltr.right() - pad.right - side / 2.0, ltr.center().y), vec2(side, side));
        let close_rect = flip(close_ltr);
        let close = ui.interact(close_rect, id.with("close"), Sense::click());
        let hovered = resp.hovered() || close.hovered();
        let classes: &[&str] = if shown { &["is-active"] } else { &[] };
        let state = if hovered { State::HOVER } else { 0 };
        let tab = Node::with("tab", classes).state(state);
        let style = look.style_of(id, &[TABBAR, tab]);
        paint_box(&painter, rect, &style);

        let show_close = shown || hovered || t.pinned;
        let text_left = ltr.left() + style.padding.left + style.border_width.left;
        let text_right = if show_close { close_ltr.left() - 4.0 } else { ltr.right() - style.padding.right };
        let fg = tint(style.color, &style);
        let mut job = LayoutJob::single_section(
            t.title.clone(),
            egui::TextFormat { font_id: look.font(&style), color: fg, ..Default::default() },
        );
        job.wrap = TextWrapping {
            max_width: (text_right - text_left).max(1.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
        let text = flip(Rect::from_x_y_ranges(text_left..=text_right.max(text_left), rect.y_range()));
        let text_x = if rtl { text.right() - galley.size().x } else { text.left() };
        painter.galley(pos2(text_x, rect.center().y - galley.size().y / 2.0), galley, fg);
        if show_close {
            let button = Node::new("button").state(button_state(&close, true));
            let b = look.style_of(close.id, &[TABBAR, tab, button]);
            paint_box(&painter, close_rect, &b);
            let inset = (b.padding.top + 2.0).min(side / 3.0);
            if t.pinned {
                pin(&painter, close_rect, tint(b.color, &b));
            } else {
                cross(&painter, close_rect.shrink(inset), tint(b.color, &b));
            }
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, shown, &t.title));
        close.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                show_close,
                if t.pinned {
                    pyrite_i18n::fill(tr("Unpin {name}"), &[("name", &t.title)])
                } else {
                    pyrite_i18n::fill(tr("Close {name}"), &[("name", &t.title)])
                },
            )
        });

        if t.pinned && close.clicked() {
            ask = Some(TabAsk::Then(i, "workspace.togglePin"));
        } else if resp.middle_clicked() || close.middle_clicked() || (show_close && close.clicked()) {
            ask = Some(TabAsk::Close(i));
        } else if resp.clicked() || close.clicked() {
            ask = Some(TabAsk::Activate(i));
        }
        let title = t.title.clone();
        let resp = resp.on_hover_text(t.path.as_ref().map_or(title, |p| p.display().to_string()));
        crate::menu::show(egui::Popup::context_menu(&resp), |ui| tab_menu(ui, look, s, i, t, false, &mut ask));
    }
    drops.bars.push((pane.id, full, spots));

    let plus_ltr = Rect::from_min_size(pos2(x, top), vec2(tab_h, tab_h));
    let rect = flip(plus_ltr);
    let resp = ui.interact(rect, ui.id().with(("new-tab", pane.id)), Sense::click());
    let b = look.style_of(resp.id, &[TABBAR, Node::new("button").state(button_state(&resp, true))]);
    paint_box(&painter, rect, &b);
    plus(&painter, rect.shrink((b.padding.top + 4.0).min(tab_h / 3.0)), tint(b.color, &b));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("New tab")));
    if resp.on_hover_text(tr("New Tab (Mod+T)")).clicked() {
        // In this pane: it gets the focus first.
        let shown = s.tab_index(pane.shown).filter(|_| pane.shown != s.tab_id());
        ask = Some(shown.map_or(TabAsk::New, |i| TabAsk::Then(i, "workspace.newTab")));
    }
    (ask, Some(flip(Rect::from_x_y_ranges(left..=plus_ltr.right(), full.y_range()))))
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
