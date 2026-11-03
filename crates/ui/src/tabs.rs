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

use crate::look::{Look, paint_box, tint};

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
pub fn bar(ui: &mut egui::Ui, look: &mut Look, s: &Session, pane: &Pane) -> (Option<TabAsk>, Option<Rect>) {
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

    let tabs: Vec<(usize, pyrite_engine::TabInfo)> =
        s.tabs().into_iter().enumerate().filter(|(_, t)| pane.tabs.contains(&t.id)).collect();
    let n = tabs.len().max(1) as f32;
    let room = (right - left - tab_h - GAP * n).max(0.0);
    let w = (room / n).min(base.max_width.unwrap_or(200.0)).max(MIN_TAB);
    let mut ask = None;
    let mut x = left;
    for (i, t) in &tabs {
        let i = *i;
        // The tab the pane shows is highlighted in every pane (the focused one has the caret).
        let shown = t.id == pane.shown;
        let rect = Rect::from_min_size(pos2(x, top), vec2(w, tab_h));
        x += w + GAP;
        let id = ui.id().with(("tab", t.id));
        let resp = ui.interact(rect, id, Sense::click());
        let side = (tab_h - pad.top - pad.bottom).max(8.0);
        let close_rect =
            Rect::from_center_size(pos2(rect.right() - pad.right - side / 2.0, rect.center().y), vec2(side, side));
        let close = ui.interact(close_rect, id.with("close"), Sense::click());
        let hovered = resp.hovered() || close.hovered();
        let classes: &[&str] = if shown { &["is-active"] } else { &[] };
        let state = if hovered { State::HOVER } else { 0 };
        let tab = Node::with("tab", classes).state(state);
        let style = look.style(&[TABBAR, tab]);
        paint_box(&painter, rect, &style);

        let show_close = shown || hovered;
        let text_left = rect.left() + style.padding.left + style.border_width.left;
        let text_right = if show_close { close_rect.left() - 4.0 } else { rect.right() - style.padding.right };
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
        painter.galley(pos2(text_left, rect.center().y - galley.size().y / 2.0), galley, fg);
        if show_close {
            let b =
                look.style(&[TABBAR, tab, Node::new("button").state(if close.hovered() { State::HOVER } else { 0 })]);
            paint_box(&painter, close_rect, &b);
            let inset = (b.padding.top + 2.0).min(side / 3.0);
            cross(&painter, close_rect.shrink(inset), tint(b.color, &b));
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, shown, &t.title));
        close.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                show_close,
                pyrite_i18n::fill(tr("Close {name}"), &[("name", &t.title)]),
            )
        });

        if resp.middle_clicked() || close.middle_clicked() || (show_close && close.clicked()) {
            ask = Some(TabAsk::Close(i));
        } else if resp.clicked() || close.clicked() {
            ask = Some(TabAsk::Activate(i));
        }
        let title = t.title.clone();
        resp.on_hover_text(t.path.as_ref().map_or(title.clone(), |p| p.display().to_string())).context_menu(|ui| {
            crate::menu::title(ui, look, if t.graph.is_some() { "graph" } else { "file-text" }, &title);
            ui.separator();
            if crate::menu::command(ui, look, s, "workspace.closeTab", Some(tr("Close"))) {
                ask = Some(TabAsk::Close(i));
                ui.close();
            }
            if crate::menu::command(ui, look, s, "workspace.closeOtherTabs", Some(tr("Close others"))) {
                ask = Some(TabAsk::CloseOthers(i));
                ui.close();
            }
            ui.separator();
            for (id, label) in
                [("workspace.splitVertical", tr("Split right")), ("workspace.splitHorizontal", tr("Split down"))]
            {
                if crate::menu::command(ui, look, s, id, Some(label)) {
                    ask = Some(TabAsk::Then(i, id));
                    ui.close();
                }
            }
        });
    }

    let rect = Rect::from_min_size(pos2(x, top), vec2(tab_h, tab_h));
    let resp = ui.interact(rect, ui.id().with(("new-tab", pane.id)), Sense::click());
    let b = look.style(&[TABBAR, Node::new("button").state(if resp.hovered() { State::HOVER } else { 0 })]);
    paint_box(&painter, rect, &b);
    plus(&painter, rect.shrink((b.padding.top + 4.0).min(tab_h / 3.0)), tint(b.color, &b));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("New tab")));
    if resp.on_hover_text(tr("New Tab (Mod+T)")).clicked() {
        // In this pane: it gets the focus first.
        let shown = s.tab_index(pane.shown).filter(|_| pane.shown != s.tab_id());
        ask = Some(shown.map_or(TabAsk::New, |i| TabAsk::Then(i, "workspace.newTab")));
    }
    (ask, Some(Rect::from_x_y_ranges(left..=rect.right(), full.y_range())))
}
