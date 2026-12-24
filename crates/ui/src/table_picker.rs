//! The table picker (owner's request, 2026-11-03, as in word processors): Insert Table from
//! the formatting bar, the editor's menu, the palette or its shortcut (`Mod+Alt+T`) opens a
//! grid of squares; the pointer or the arrows choose the size, a click or Enter inserts it
//! (`table.insert`), Escape or a click elsewhere gives up. The top row is the header.

use egui::{Key, Modifiers, Pos2, Sense, vec2};
use pyrite_engine::style::Node;
use pyrite_i18n::{fill, tr, trn};
use serde_json::json;

use crate::App;
use crate::look::{color, paint_box};
use crate::menu::MENU;

/// The grid's side, in squares.
pub const GRID: usize = 10;
/// A square's side and the gap between squares, in points.
const SQUARE: f32 = 16.0;
const GAP: f32 = 3.0;

/// The picker while it is open: where (its top left; `None`: under the caret) and the size
/// chosen, the header included.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TablePicker {
    /// Its top left; `None`: under the caret.
    pub at: Option<Pos2>,
    /// Columns chosen.
    pub columns: usize,
    /// Rows chosen, the header included.
    pub rows: usize,
    /// It was shown in a frame before: the click that opened it is not a click elsewhere.
    shown: bool,
}

impl TablePicker {
    /// Open at `at`, on a small table: three by three.
    pub fn new(at: Option<Pos2>) -> Self {
        TablePicker { at, columns: 3, rows: 3, shown: false }
    }
}

impl App {
    /// Paint the picker, take its keys and clicks.
    pub(crate) fn table_picker(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.table_picker else { return };
        // Some(true): insert; Some(false): give up.
        let mut done = None;
        ctx.input_mut(|i| {
            let mut key = |k: Key| i.consume_key(Modifiers::NONE, k);
            if key(Key::ArrowRight) {
                p.columns = (p.columns + 1).min(GRID);
            }
            if key(Key::ArrowLeft) {
                p.columns = p.columns.saturating_sub(1).max(1);
            }
            if key(Key::ArrowDown) {
                p.rows = (p.rows + 1).min(GRID);
            }
            if key(Key::ArrowUp) {
                p.rows = p.rows.saturating_sub(1).max(2);
            }
            if key(Key::Enter) {
                done = Some(true);
            }
            if key(Key::Escape) {
                done = Some(false);
            }
        });
        let at = p.at.or_else(|| {
            let caret = self.editor.point_of(&self.session.tab.doc, self.session.tab.sel.focus)?;
            Some(caret + vec2(0.0, 14.0))
        });
        let at = at.unwrap_or_else(|| ctx.content_rect().center() - vec2(100.0, 100.0));
        let cell = self.look.style(&[MENU, Node::new("cell")]);
        let chosen = self.look.style(&[MENU, Node::with("cell", &["is-selected"])]);
        let label = self.look.style(&[MENU, Node::new("item")]);
        let font = self.look.font(&label);
        let area = egui::Area::new(egui::Id::new("table-picker")).order(egui::Order::Foreground).fixed_pos(at).show(
            ctx,
            |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let side = GRID as f32 * (SQUARE + GAP) - GAP;
                    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tr("Table size")));
                    if let Some(pos) = resp.hover_pos() {
                        let c = ((pos.x - rect.left()) / (SQUARE + GAP)).floor().max(0.0) as usize + 1;
                        let r = ((pos.y - rect.top()) / (SQUARE + GAP)).floor().max(0.0) as usize + 1;
                        p.columns = c.clamp(1, GRID);
                        p.rows = r.clamp(2, GRID);
                    }
                    if resp.clicked() {
                        done = Some(true);
                    }
                    for r in 0..GRID {
                        for c in 0..GRID {
                            let min = rect.min + vec2(c as f32 * (SQUARE + GAP), r as f32 * (SQUARE + GAP));
                            let square = egui::Rect::from_min_size(min, vec2(SQUARE, SQUARE));
                            let style = if c < p.columns && r < p.rows { &chosen } else { &cell };
                            paint_box(ui.painter(), square, style);
                        }
                    }
                    let body = p.rows.saturating_sub(1);
                    let what = fill(
                        trn(
                            "{columns} × {rows} (a header and {n} row)",
                            "{columns} × {rows} (a header and {n} rows)",
                            body as u64,
                        ),
                        &[("columns", &p.columns), ("rows", &p.rows), ("n", &body)],
                    );
                    ui.label(egui::RichText::new(what).font(font).color(color(label.color)));
                });
            },
        );
        if p.shown && area.response.clicked_elsewhere() && done.is_none() {
            done = Some(false);
        }
        match done {
            Some(true) => {
                self.table_picker = None;
                self.run("table.insert", json!({"rows": p.rows.saturating_sub(1).max(1), "columns": p.columns}));
                self.editor.reveal = true;
            }
            Some(false) => self.table_picker = None,
            None => self.table_picker = Some(TablePicker { shown: true, ..p }),
        }
    }
}
