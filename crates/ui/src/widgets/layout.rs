//! A module's tree laid out: each widget a few boxes, texts and pages in the theme's styles, with
//! the places a click acts on. The nodes are `widget`'s children in the style tree
//! (`editor widget th`, `sidebar widget cell`): the vocabulary says them all.
//!
//! A tree is cut into *slices*, one under the other (a table's row, a list's item), and laid out
//! some of them a frame ([`Laid::go_on`]): a table of a thousand rows opens as fast as one of ten,
//! and its height is guessed until it is known, as a long note's is.

use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Color32, Galley, Painter, Pos2, Rect, Vec2, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::extend::{Action, Card, Cell, Field, FieldKind, Lane, Tone, Widget};
use pyrite_engine::model::Document;
use pyrite_engine::sound::Sound;
use pyrite_engine::style::{ComputedStyle, Node};

use crate::editor::{Editor, Written};
use crate::look::{Look, color, paint_box, tint};

/// Slices laid out in a frame, at least: more than a screen holds.
const SLICES: usize = 60;
/// Rows of a table its columns' widths are found from; those below follow.
const SAMPLE: usize = 60;
/// The least width of a table's column.
const LEAST_COLUMN: f32 = 40.0;
/// How far what is nested goes to the right, in ems.
const INDENT: f32 = 1.6;
/// The room of a task's box or of a bullet, in ems.
const MARK: f32 = 1.5;
/// A board's lane's width, and the room between two.
pub(super) const LANE: f32 = 272.0;
pub(super) const LANE_GAP: f32 = 12.0;

/// What a click does.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Run a command.
    Run(Action),
    /// Follow a link, by its target.
    Follow(String),
    /// Set something: its control is drawn there, where there can be one.
    Set(Box<Field>),
    /// Fold a part, or unfold it.
    Flip(u64),
}

impl Act {
    /// What setting `field` to `value` runs.
    pub fn set(field: &Field, value: serde_json::Value) -> Act {
        let mut action = field.action.clone();
        if !action.params.is_object() {
            action.params = serde_json::json!({});
        }
        if let Some(params) = action.params.as_object_mut() {
            params.insert(field.param.clone(), value);
        }
        Act::Run(action)
    }

    /// Whether it opens a note: what a phone's drawer closes for.
    pub fn opens(&self, s: &Session) -> bool {
        match self {
            Act::Run(action) => s.registry().get(&action.command).is_some_and(|c| c.loads),
            Act::Follow(_) => true,
            Act::Set(_) | Act::Flip(_) => false,
        }
    }
}

/// What a place is, for who doesn't see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// A button; `true`: it shows pressed.
    Button(bool),
    /// A box, ticked or not.
    Checkbox(bool),
    /// A link.
    Link,
}

/// A place a click acts on.
#[derive(Clone, Debug)]
pub struct Hit {
    /// Where.
    pub rect: Rect,
    /// What it does.
    pub act: Act,
    /// What it says.
    pub label: String,
    /// What it is.
    pub role: Role,
    /// It says something the eye doesn't see: shown when hovered.
    pub hint: bool,
}

/// Something painted.
#[derive(Clone)]
enum Item {
    /// A box, in the second style while the pointer is over it.
    Box(Rect, Arc<ComputedStyle>, Option<Arc<ComputedStyle>>),
    Text(Pos2, Arc<Galley>, Color32),
    Page(Pos2, Arc<Written>),
    Check(Rect, char, Arc<ComputedStyle>),
    Icon(Rect, String, Color32),
    Dot(Pos2, f32, Color32),
}

/// A widget laid out, from the origin.
#[derive(Clone, Default)]
pub struct Piece {
    items: Vec<Item>,
    hits: Vec<Hit>,
    size: Vec2,
    /// The middle of its first row: what is beside it is centred on it.
    middle: f32,
}

impl Piece {
    fn moved(mut self, by: Vec2) -> Piece {
        for item in &mut self.items {
            match item {
                Item::Box(r, ..) | Item::Check(r, ..) | Item::Icon(r, ..) => *r = r.translate(by),
                Item::Text(p, ..) | Item::Page(p, _) | Item::Dot(p, ..) => *p += by,
            }
        }
        self.hits.iter_mut().for_each(|h| h.rect = h.rect.translate(by));
        self
    }

    /// Put `other` in it, moved by `by`.
    fn put(&mut self, other: Piece, by: Vec2) {
        self.size = self.size.max(by + other.size);
        let other = other.moved(by);
        self.items.extend(other.items);
        self.hits.extend(other.hits);
    }

    /// The room it takes.
    pub fn size(&self) -> Vec2 {
        self.size
    }

    /// Where a click acts.
    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    /// Paint it with its corner at `at`; `pointer`: where the pointer is, if it is there.
    pub fn paint(&self, painter: &Painter, at: Pos2, sound: &Sound, pointer: Option<Pos2>) {
        let by = at.to_vec2();
        let over = |r: &Rect| pointer.is_some_and(|p| r.contains(p));
        for item in &self.items {
            match item {
                Item::Box(r, style, hover) => {
                    let r = r.translate(by);
                    paint_box(painter, r, hover.as_ref().filter(|_| over(&r)).unwrap_or(style));
                }
                Item::Text(p, g, c) => {
                    painter.galley(*p + by, Arc::clone(g), *c);
                }
                Item::Page(p, page) => page.paint(painter, *p + by, sound),
                Item::Check(r, status, style) => paint_check(painter, r.translate(by), *status, style),
                Item::Icon(r, name, c) => crate::icons::paint(name, painter, r.translate(by), *c),
                Item::Dot(p, r, c) => {
                    painter.circle_filled(*p + by, *r, *c);
                }
            }
        }
    }

    /// What a click at `p` does, `p` from its corner.
    pub fn hit(&self, p: Pos2) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| h.rect.contains(p))
    }

    /// The texts it shows, top to bottom (tests).
    #[cfg(test)]
    pub fn texts(&self) -> Vec<String> {
        self.items
            .iter()
            .filter_map(|i| match i {
                Item::Text(_, g, _) => Some(g.text().to_string()),
                Item::Page(_, page) => Some(page.shown_text()),
                _ => None,
            })
            .collect()
    }
}

/// A task's box: empty, ticked, or with the mark a person put there.
fn paint_check(painter: &Painter, r: Rect, status: char, style: &ComputedStyle) {
    let c = tint(style.color, style);
    let stroke = egui::Stroke::new((r.width() / 9.0).max(1.2), c);
    match status {
        'x' | 'X' => {
            painter.rect_filled(r, r.width() / 5.0, c);
            let ink = egui::Stroke::new((r.width() / 7.0).max(1.4), Color32::WHITE);
            let p = |x: f32, y: f32| pos2(r.left() + x * r.width(), r.top() + y * r.height());
            painter.line_segment([p(0.22, 0.52), p(0.42, 0.72)], ink);
            painter.line_segment([p(0.42, 0.72), p(0.78, 0.30)], ink);
        }
        _ => {
            painter.rect_stroke(r, r.width() / 5.0, stroke, egui::StrokeKind::Inside);
            if status != ' ' {
                let font = egui::FontId::proportional(r.height() * 0.85);
                painter.text(r.center(), egui::Align2::CENTER_CENTER, status, font, c);
            }
        }
    }
}

/// What laying out takes.
pub(super) struct Maker<'a> {
    pub ui: &'a egui::Ui,
    pub look: &'a mut Look,
    pub s: &'a Session,
    pub pages: &'a mut Editor,
    pub folds: &'a std::collections::HashSet<u64>,
    /// The node all is under.
    pub root: Node<'static>,
    /// The tree's identity: what its folds are known by.
    pub tree: u64,
    /// Controls are drawn in it (a panel, a tab); in a note, a field shows what it holds.
    pub live: bool,
}

const WIDGET: Node<'static> = Node::new("widget");

impl Maker<'_> {
    fn style(&mut self, nodes: &[Node<'_>]) -> Arc<ComputedStyle> {
        let mut path = vec![self.root, WIDGET];
        path.extend_from_slice(nodes);
        self.look.style(&path)
    }

    /// The style of a text said in this tone.
    fn toned(&mut self, tone: Tone) -> Arc<ComputedStyle> {
        match tone {
            Tone::Plain => self.style(&[]),
            Tone::Faint => self.style(&[Node::with("span", &["faint"])]),
            Tone::Strong => self.style(&[Node::with("span", &["strong"])]),
            Tone::Error => self.style(&[Node::with("span", &["error"])]),
        }
    }

    fn galley(&mut self, text: &str, style: &ComputedStyle, width: f32) -> Arc<Galley> {
        let mut job = LayoutJob::single_section(text.to_string(), self.look.text_format(style));
        job.wrap = TextWrapping { max_width: width.max(20.0), ..Default::default() };
        self.ui.fonts_mut(|f| f.layout_job(job))
    }

    /// A text in a style, wrapped at `width`.
    fn text(&mut self, text: &str, style: &Arc<ComputedStyle>, width: f32) -> Piece {
        let galley = self.galley(text, style, width);
        let size = galley.size();
        let middle = galley.rows.first().map_or(size.y / 2.0, |r| r.rect().center().y);
        let items = vec![Item::Text(Pos2::ZERO, galley, tint(style.color, style))];
        Piece { items, hits: Vec::new(), size, middle }
    }

    /// Markdown, its links and its callouts' folds in place.
    fn markdown(&mut self, text: &str, width: f32) -> Piece {
        let Ok(mut doc) = Document::from_text(text.trim_end_matches('\n')) else { return Piece::default() };
        // A callout folded by a click: each title line is known by its place and its text.
        for (i, b) in doc.blocks.iter_mut().enumerate() {
            if !self.folds.is_empty() && self.folds.contains(&fold_id(self.tree, i, &b.text)) {
                let b = Arc::make_mut(b);
                b.folded = !b.folded;
            }
        }
        let folds: Vec<(usize, u64)> = doc
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| b.text.contains("[!"))
            .map(|(i, b)| (i, fold_id(self.tree, i, &b.text)))
            .collect();
        let page = Arc::new(self.pages.page_of(self.ui, self.look, self.s, doc, width));
        let mut hits = Vec::new();
        for (rect, label, target) in page.links(Pos2::ZERO) {
            hits.push(Hit { rect, act: Act::Follow(target), label, role: Role::Link, hint: false });
        }
        for (line, id) in folds {
            if let Some(rect) = page.fold_of(line) {
                hits.push(Hit {
                    rect,
                    act: Act::Flip(id),
                    label: String::new(),
                    role: Role::Button(false),
                    hint: false,
                });
            }
        }
        let size = vec2(page.text_width().max(page.boxed_width()).min(width), page.size.y);
        Piece { size, middle: page.first_row(), hits, items: vec![Item::Page(Pos2::ZERO, page)] }
    }

    /// `widget` laid out in `width`.
    pub fn piece(&mut self, widget: &Widget, width: f32) -> Piece {
        match widget {
            Widget::Column { children } => self.column(children, width),
            Widget::Row { children } => self.row(children, width),
            Widget::Text { text, tone } => {
                let style = self.toned(*tone);
                self.text(text, &style, width)
            }
            Widget::Markdown { text } => self.markdown(text, width),
            Widget::Heading { text, level } => {
                self.markdown(&format!("{} {}", "#".repeat(usize::from(*level).clamp(1, 6)), one_line(text)), width)
            }
            Widget::List { items } => {
                let mut out = Piece::default();
                for item in items {
                    let piece = self.item(item, width);
                    out.put_under(piece, 0.0);
                }
                out
            }
            Widget::Task { children, .. } => {
                let mut out = self.task(widget, width);
                let indent = self.em() * INDENT;
                for child in children {
                    let piece = self.piece(child, (width - indent).max(LEAST_COLUMN));
                    out.put_under(piece, indent);
                }
                out
            }
            Widget::Table { columns, rows } => {
                let grid = self.grid(columns, rows, width);
                let mut out = self.table_row(&grid, Row::Head(columns));
                for row in rows {
                    let piece = self.table_row(&grid, Row::Body(row));
                    out.put_under(piece, 0.0);
                }
                out
            }
            Widget::Button { label, icon, active, action } => self.button(label, icon, *active, action, width),
            Widget::Link { text, action } => {
                let style = self.style(&[Node::new("a")]);
                let mut piece = self.text(text, &style, width);
                let rect = Rect::from_min_size(Pos2::ZERO, piece.size);
                let act = Act::Run(action.clone());
                piece.hits.push(Hit { rect, act, label: text.clone(), role: Role::Link, hint: false });
                piece
            }
            Widget::Pill { key, value } => self.pill(key, value, width),
            Widget::Progress { value, max } => self.progress(*value, *max, width),
            Widget::Grid { columns, cells } => self.cells(*columns, cells, width),
            Widget::Board { lanes, .. } => {
                let mut out = Piece::default();
                let mut x = 0.0;
                for lane in lanes {
                    let piece = self.lane(lane);
                    out.put(piece, vec2(x, 0.0));
                    x += LANE + LANE_GAP;
                }
                out
            }
            Widget::Field(field) => self.field(field, width),
            Widget::Rule => {
                let style = self.style(&[Node::new("hr")]);
                let y = style.margin.top;
                let h = style.border_width.top.max(1.0);
                let rect = Rect::from_min_size(pos2(0.0, y), vec2(width, h));
                let items = vec![Item::Box(rect, style.clone(), None)];
                let size = vec2(width, y + h + style.margin.bottom);
                Piece { items, hits: Vec::new(), size, middle: y }
            }
        }
    }

    /// The font's size here.
    fn em(&mut self) -> f32 {
        self.style(&[]).font_size.max(6.0)
    }

    fn column(&mut self, children: &[Widget], width: f32) -> Piece {
        let gap = if is_list(children) { 0.0 } else { self.style(&[]).padding.top };
        let mut out = Piece::default();
        for (i, child) in children.iter().enumerate() {
            let piece = self.piece(child, width);
            if i == 0 {
                out.middle = piece.middle;
            } else {
                out.size.y += gap;
            }
            out.put_under(piece, 0.0);
        }
        out
    }

    /// Side by side, on a row of their own when they don't fit, each row's middles on one line.
    fn row(&mut self, children: &[Widget], width: f32) -> Piece {
        let gap = self.em() * 0.5;
        let mut rows: Vec<Vec<Piece>> = Vec::new();
        let mut x = 0.0f32;
        for child in children {
            let piece = self.piece(child, width);
            if x > 0.0 && x + piece.size.x > width {
                x = 0.0;
            }
            if x == 0.0 {
                rows.push(Vec::new());
            }
            x += piece.size.x + gap;
            if let Some(row) = rows.last_mut() {
                row.push(piece);
            }
        }
        let mut out = Piece::default();
        for row in rows {
            let middle = row.iter().map(|p| p.middle).fold(0.0, f32::max);
            let mut line = Piece { middle, ..Piece::default() };
            let mut x = 0.0;
            for piece in row {
                let (w, y) = (piece.size.x, middle - piece.middle);
                line.put(piece, vec2(x, y));
                x += w + gap;
            }
            if out.size.y > 0.0 {
                out.size.y += gap * 0.5;
            } else {
                out.middle = middle;
            }
            out.put_under(line, 0.0);
        }
        out
    }

    /// A list's item: Markdown of one line is a list item of the note's own.
    fn item(&mut self, item: &Widget, width: f32) -> Piece {
        if let Widget::Markdown { text } = item {
            let mut lines = text.lines();
            let first = format!("- {}", lines.next().unwrap_or(""));
            let rest = lines.map(|l| format!("\n  {l}")).collect::<String>();
            return self.markdown(&(first + &rest), width);
        }
        let em = self.em();
        let mark = em * MARK;
        let content = self.piece(item, (width - mark).max(LEAST_COLUMN));
        let style = self.style(&[Node::new("li")]);
        let mut out = Piece { middle: content.middle, ..Piece::default() };
        let dot = pos2(1.0 + em * 0.425, content.middle);
        out.put(content, vec2(mark, 0.0));
        out.items.push(Item::Dot(dot, (em * 0.16).max(2.0), color(style.color)));
        out
    }

    /// A task's own line: its box, its text, the note it is from.
    fn task(&mut self, task: &Widget, width: f32) -> Piece {
        let Widget::Task { status, text, toggle, from, .. } = task else { return Piece::default() };
        let done = matches!(status, 'x' | 'X');
        let classes: &[&str] = if done { &["done"] } else { &[] };
        let style = self.style(&[Node::with("li", classes)]);
        let em = style.font_size.max(6.0);
        let mark = em * MARK;
        let room = (width - mark).max(LEAST_COLUMN);
        let mut content = self.markdown(text, room);
        if let Some((name, action)) = from {
            let faint = self.style(&[Node::with("a", &["from"])]);
            let mut link = self.text(name, &faint, room);
            let rect = Rect::from_min_size(Pos2::ZERO, link.size);
            link.hits.push(Hit {
                rect,
                act: Act::Run(action.clone()),
                label: name.clone(),
                role: Role::Link,
                hint: false,
            });
            let gap = em * 0.6;
            // Beside a text of one row, if it fits; else under it.
            let one_row = content.size.y < em * 2.4;
            if one_row && content.size.x + gap + link.size.x <= room {
                let at = vec2(content.size.x + gap, content.middle - link.middle);
                content.put(link, at);
            } else {
                content.put_under(link, 0.0);
            }
        }
        let mut out = Piece { middle: content.middle, ..Piece::default() };
        let side = (em * 0.85).max(8.0);
        let rect = Rect::from_min_size(pos2(1.0, content.middle - side / 2.0), Vec2::splat(side));
        out.put(content, vec2(mark, 0.0));
        out.items.push(Item::Check(rect, *status, style));
        if let Some(action) = toggle {
            let rect = rect.expand(3.0);
            let act = Act::Run(action.clone());
            out.hits.push(Hit { rect, act, label: text.clone(), role: Role::Checkbox(done), hint: false });
        }
        out
    }

    fn button(&mut self, label: &str, icon: &str, active: bool, action: &Action, width: f32) -> Piece {
        let classes: &[&str] = if active { &["is-active"] } else { &[] };
        let style = self.style(&[Node::with("button", classes)]);
        let hover = self.style(&[Node::with("button", classes).state(pyrite_engine::style::State::HOVER)]);
        let inset = crate::look::inset(&style);
        let (left, top) = (f32::from(inset.left), f32::from(inset.top));
        let drawn = pyrite_engine::icons::path(icon).is_some();
        let mut inner = if drawn {
            let side = self.look.target(style.font_size * 1.25);
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(side));
            let items = vec![Item::Icon(rect, icon.to_string(), tint(style.color, &style))];
            Piece { items, hits: Vec::new(), size: rect.size(), middle: side / 2.0 }
        } else {
            self.text(label, &style, width - inset.sum().x)
        };
        let size = vec2(inner.size.x + inset.sum().x, self.look.target(inner.size.y + inset.sum().y));
        let rect = Rect::from_min_size(Pos2::ZERO, size);
        let down = ((size.y - inset.sum().y - inner.size.y) / 2.0).max(0.0) + top;
        inner = inner.moved(vec2(left, down));
        let mut items = vec![Item::Box(rect, style, Some(hover))];
        items.append(&mut inner.items);
        let act = Act::Run(action.clone());
        let hits = vec![Hit { rect, act, label: label.to_string(), role: Role::Button(active), hint: drawn }];
        Piece { items, hits, size, middle: size.y / 2.0 }
    }

    fn pill(&mut self, key: &str, value: &str, width: f32) -> Piece {
        let style = self.style(&[Node::new("pill")]);
        let inset = crate::look::inset(&style);
        let room = (width - inset.sum().x).max(LEAST_COLUMN);
        let mut inner = Piece::default();
        if !key.is_empty() {
            let named = self.style(&[Node::new("pill"), Node::with("span", &["field-key"])]);
            let k = self.text(key, &named, room);
            inner.middle = k.middle;
            inner.put(k, Vec2::ZERO);
            inner.size.x += style.font_size * 0.5;
        }
        let v = self.text(value, &style, (room - inner.size.x).max(LEAST_COLUMN));
        inner.middle = inner.middle.max(v.middle);
        let x = inner.size.x;
        inner.put(v, vec2(x, 0.0));
        let size = inner.size + inset.sum();
        let mut out = Piece { size, middle: inner.middle + f32::from(inset.top), ..Piece::default() };
        out.items.push(Item::Box(Rect::from_min_size(Pos2::ZERO, size), style, None));
        out.put(inner, vec2(f32::from(inset.left), f32::from(inset.top)));
        out
    }

    /// A setting: its name and what it is about, its control at the end of the row, or under them in
    /// a narrow panel.
    fn field(&mut self, field: &Field, width: f32) -> Piece {
        let em = self.em();
        let room = match field.kind {
            FieldKind::Toggle => em * 2.6,
            FieldKind::Color => em * 3.2,
            _ => (em * 10.0).min(width),
        };
        let beside = matches!(field.kind, FieldKind::Toggle | FieldKind::Color) || width > em * 24.0;
        let texts = if beside { (width - room - em).max(LEAST_COLUMN) } else { width };
        let plain = self.toned(Tone::Plain);
        let mut out = self.text(&field.label, &plain, texts);
        if !field.description.is_empty() {
            let faint = self.toned(Tone::Faint);
            let about = self.text(&field.description, &faint, texts);
            out.put_under(about, 0.0);
        }
        let tall = self.look.target(em * 1.7);
        let at = if beside { pos2(width - room, 0.0) } else { pos2(0.0, out.size.y + 2.0) };
        let rect = Rect::from_min_size(at, vec2(if beside { room } else { width }, tall));
        out.size = vec2(width, out.size.y.max(rect.bottom()) + em * 0.3);
        if !self.live {
            match (&field.kind, field.value.as_bool()) {
                (FieldKind::Toggle, on) => {
                    let style = self.style(&[Node::new("li")]);
                    let side = em * 0.85;
                    let r = Rect::from_min_size(rect.min + vec2(room - side - 2.0, em * 0.3), Vec2::splat(side));
                    out.items.push(Item::Check(r, if on == Some(true) { 'x' } else { ' ' }, style));
                }
                _ => {
                    let shown = field.value.as_str().map_or_else(|| field.value.to_string(), str::to_string);
                    let value = self.text(&shown, &plain, rect.width()).moved(rect.min.to_vec2());
                    out.items.extend(value.items);
                }
            }
        }
        let role = match field.kind {
            FieldKind::Toggle => Role::Checkbox(field.value.as_bool().unwrap_or(false)),
            _ => Role::Button(false),
        };
        let act = Act::Set(Box::new(field.clone()));
        out.hits.push(Hit { rect, act, label: field.label.clone(), role, hint: false });
        out
    }

    fn progress(&mut self, value: f64, max: f64, width: f32) -> Piece {
        let track = self.style(&[Node::new("progress")]);
        let bar = self.style(&[Node::new("progress"), Node::with("span", &["bar"])]);
        let share = if max > 0.0 && value.is_finite() { (value / max).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let size = vec2(width.min(200.0), (track.font_size * 0.5).max(4.0));
        let rect = Rect::from_min_size(Pos2::ZERO, size);
        let done = Rect::from_min_size(Pos2::ZERO, vec2(size.x * share, size.y));
        let items = vec![Item::Box(rect, track, None), Item::Box(done, bar, None)];
        Piece { items, hits: Vec::new(), size, middle: size.y / 2.0 }
    }

    /// Cells of one size, across the width (a month's days).
    fn cells(&mut self, columns: usize, cells: &[Cell], width: f32) -> Piece {
        let columns = columns.max(1);
        let w = (width / columns as f32).max(1.0);
        let plain = self.style(&[Node::new("cell")]);
        let inset = crate::look::inset(&plain);
        let row_h = plain.font_size * plain.line_height.max(1.0);
        let dotted = cells.iter().any(|c| c.dots > 0);
        let dot_h = if dotted { plain.font_size * 0.45 } else { 0.0 };
        let h = self.look.target(row_h + inset.sum().y + dot_h);
        let mut out = Piece::default();
        for (i, cell) in cells.iter().enumerate() {
            let (col, row) = (i % columns, i / columns);
            let r = Rect::from_min_size(pos2(col as f32 * w, row as f32 * h), vec2(w, h)).shrink(1.0);
            self.cell(cell, r, dot_h, &mut out);
        }
        let rows = cells.len().div_ceil(columns);
        out.size = vec2(width, rows as f32 * h);
        out.middle = h / 2.0;
        out
    }

    fn cell(&mut self, cell: &Cell, r: Rect, dot_h: f32, out: &mut Piece) {
        let mut classes = Vec::new();
        for (class, on) in [
            ("is-selected", cell.selected),
            ("is-current", cell.current),
            ("faint", cell.tone == Tone::Faint),
            ("strong", cell.tone == Tone::Strong),
        ] {
            if on {
                classes.push(class);
            }
        }
        let node = Node::with("cell", &classes);
        let style = self.style(&[node]);
        let hover = cell.action.is_some().then(|| self.style(&[node.state(pyrite_engine::style::State::HOVER)]));
        out.items.push(Item::Box(r, Arc::clone(&style), hover));
        let galley = self.galley(&cell.text, &style, r.width());
        let ink = tint(style.color, &style);
        let text_at = pos2(r.center().x - galley.size().x / 2.0, r.center().y - (galley.size().y + dot_h) / 2.0);
        out.items.push(Item::Text(text_at, Arc::clone(&galley), ink));
        // More than four dots are four: the eye doesn't count them.
        let dots = cell.dots.min(4);
        let (radius, step) = (style.font_size * 0.12, style.font_size * 0.4);
        let mark = self.style(&[node, Node::with("span", &["dot"])]);
        for k in 0..dots {
            let x = r.center().x + (k as f32 - (dots as f32 - 1.0) / 2.0) * step;
            let y = text_at.y + galley.size().y + dot_h * 0.3;
            out.items.push(Item::Dot(pos2(x, y), radius.max(1.5), tint(mark.color, &mark)));
        }
        if let Some(action) = &cell.action {
            let (label, hint) = if cell.hint.is_empty() { (&cell.text, false) } else { (&cell.hint, true) };
            let act = Act::Run(action.clone());
            let role = Role::Button(cell.selected);
            out.hits.push(Hit { rect: r, act, label: label.clone(), role, hint });
        }
    }

    /// A lane as it shows in a note: its name, its cards. (In a tab, [`super::host`] places them, to
    /// scroll and to move them.)
    fn lane(&mut self, lane: &Lane) -> Piece {
        let style = self.style(&[Node::new("lane")]);
        let inset = crate::look::inset(&style);
        let room = LANE - inset.sum().x;
        let mut inner = self.lane_head(lane, room);
        let gap = style.font_size * 0.5;
        for card in &lane.cards {
            inner.size.y += gap;
            let piece = self.card(card, room, false);
            inner.put_under(piece, 0.0);
        }
        let size = vec2(LANE, inner.size.y + inset.sum().y);
        let mut out = Piece { size, ..Piece::default() };
        out.items.push(Item::Box(Rect::from_min_size(Pos2::ZERO, size), style, None));
        out.put(inner, vec2(f32::from(inset.left), f32::from(inset.top)));
        out
    }

    /// A lane's name, and what is said beside it.
    pub fn lane_head(&mut self, lane: &Lane, width: f32) -> Piece {
        let title = self.style(&[Node::new("lane"), Node::with("span", &["strong"])]);
        let faint = self.style(&[Node::new("lane"), Node::with("span", &["faint"])]);
        let detail = self.text(&lane.detail, &faint, width);
        let mut out = self.text(&lane.title, &title, width - detail.size.x - title.font_size);
        let at = vec2(out.size.x + title.font_size * 0.5, out.middle - detail.middle);
        out.put(detail, at);
        out
    }

    /// A card `width` wide, in its box.
    pub fn card(&mut self, card: &Card, width: f32, held: bool) -> Piece {
        let classes: &[&str] = if held { &["is-selected"] } else { &[] };
        let node = Node::with("card", classes);
        let style = self.style(&[node]);
        let hover = self.style(&[node.state(pyrite_engine::style::State::HOVER)]);
        let inset = crate::look::inset(&style);
        let room = (width - inset.sum().x).max(LEAST_COLUMN);
        let inner = match card.status {
            Some(status) => {
                let task = Widget::Task {
                    status,
                    text: card.text.clone(),
                    toggle: card.toggle.clone(),
                    from: None,
                    children: Vec::new(),
                };
                self.task(&task, room)
            }
            None => self.markdown(&card.text, room),
        };
        let size = vec2(width, inner.size.y + inset.sum().y);
        let mut out = Piece { size, middle: size.y / 2.0, ..Piece::default() };
        out.items.push(Item::Box(Rect::from_min_size(Pos2::ZERO, size), style, Some(hover)));
        out.put(inner, vec2(f32::from(inset.left), f32::from(inset.top)));
        out.size = size;
        out
    }

    /// A table's columns: each as wide as its widest cell among the first rows, narrowed for the
    /// table to fit.
    fn grid(&mut self, columns: &[String], rows: &[Vec<Widget>], width: f32) -> Grid {
        let n = rows.iter().take(SAMPLE).map(Vec::len).max().unwrap_or(0).max(columns.len()).max(1);
        let td = self.style(&[Node::new("td")]);
        let pad = crate::look::inset(&td).sum().x;
        let mut wide: Vec<f32> = vec![0.0; n];
        // A column narrows down to its longest word: one cut in two can't be read.
        let mut words: Vec<f32> = vec![0.0; n];
        let th = self.style(&[Node::new("th")]);
        for (w, name) in wide.iter_mut().zip(columns) {
            *w = self.galley(name, &th, width).size().x + pad;
        }
        for (w, name) in words.iter_mut().zip(columns) {
            *w = self.longest_word(name, &th) + pad + 1.0;
        }
        for row in rows.iter().take(SAMPLE) {
            for (w, cell) in wide.iter_mut().zip(row) {
                *w = w.max(self.piece(cell, width).size.x + pad + 1.0);
            }
            for (w, cell) in words.iter_mut().zip(row) {
                *w = w.max(self.least_width(cell, &td) + pad + 1.0);
            }
        }
        // The widest give way until all fit.
        let share = LEAST_COLUMN.max(width / n as f32 * 0.6);
        let least: Vec<f32> =
            wide.iter().zip(&words).map(|(w, word)| w.min(word.max(LEAST_COLUMN)).min(share.max(*word))).collect();
        let over = (wide.iter().sum::<f32>() - width).max(0.0);
        let slack: f32 = wide.iter().zip(&least).map(|(w, l)| w - l).sum();
        if over > 0.0 && slack > 0.0 {
            let share = (over / slack).min(1.0);
            wide.iter_mut().zip(&least).for_each(|(w, l)| *w -= (*w - l) * share);
        }
        // Whole points: the lines under two cells side by side meet.
        wide.iter_mut().for_each(|w| *w = if over > 0.0 { w.floor() } else { w.ceil() });
        Grid { widths: wide }
    }

    /// The width of the longest word of `text`.
    fn longest_word(&mut self, text: &str, style: &ComputedStyle) -> f32 {
        let word = text.split_whitespace().max_by_key(|w| w.chars().count()).unwrap_or("");
        if word.chars().count() > LONG_WORD {
            return 0.0;
        }
        // With the space after it, which would start the next row if it didn't fit in this one.
        let wide = self.galley(&format!("{word} "), style, f32::INFINITY).size().x;
        let bullet = if text.starts_with("- ") { self.em() * MARK } else { 0.0 };
        wide + bullet
    }

    /// What a cell can't be narrower than, for its words to stay whole. Of what isn't text: nothing
    /// said.
    fn least_width(&mut self, cell: &Widget, style: &ComputedStyle) -> f32 {
        match cell {
            Widget::Text { text, .. } | Widget::Markdown { text } | Widget::Link { text, .. } => {
                self.longest_word(text, style)
            }
            Widget::List { items } => {
                let widest = items.iter().map(|i| self.least_width(i, style)).fold(0.0, f32::max);
                widest + self.em() * MARK
            }
            _ => 0.0,
        }
    }

    fn table_row(&mut self, grid: &Grid, row: Row<'_>) -> Piece {
        let tag = if matches!(row, Row::Head(_)) { "th" } else { "td" };
        let style = self.style(&[Node::new(tag)]);
        let inset = crate::look::inset(&style);
        let mut cells = Vec::new();
        let mut height = style.font_size * style.line_height.max(1.0);
        for (i, w) in grid.widths.iter().enumerate() {
            let room = (w - inset.sum().x).max(8.0);
            let piece = match row {
                Row::Head(names) => names.get(i).map(|t| self.text(t, &style, room)),
                Row::Body(cells) => cells.get(i).map(|c| self.piece(c, room)),
            };
            let piece = piece.unwrap_or_default();
            height = height.max(piece.size.y);
            cells.push(piece);
        }
        let height = height + inset.sum().y;
        let mut out = Piece::default();
        let mut x = 0.0;
        for (piece, w) in cells.into_iter().zip(&grid.widths) {
            let r = Rect::from_min_size(pos2(x, 0.0), vec2(*w, height));
            out.items.push(Item::Box(r, Arc::clone(&style), None));
            out.put(piece, vec2(x + f32::from(inset.left), f32::from(inset.top)));
            x += w;
        }
        out.size = vec2(x, height);
        out.middle = height / 2.0;
        out
    }
}

impl Piece {
    /// Put `other` under what it holds.
    fn put_under(&mut self, other: Piece, x: f32) {
        let y = self.size.y;
        self.put(other, vec2(x, y));
    }
}

/// Whether these are the items of one list, which sit close together.
fn is_list(children: &[Widget]) -> bool {
    children.iter().all(|c| matches!(c, Widget::Task { .. } | Widget::List { .. }))
}

/// What a foldable callout is known by: its tree, its line.
fn fold_id(tree: u64, line: usize, text: &str) -> u64 {
    super::hash_of(&(tree, line, text))
}

/// A text on one line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Letters past which a word is a path or an address: it may be cut.
const LONG_WORD: usize = 24;

/// A table's columns' widths.
struct Grid {
    widths: Vec<f32>,
}

#[derive(Clone, Copy)]
enum Row<'a> {
    Head(&'a [String]),
    Body(&'a [Widget]),
}

/// A part of a tree that is under the one before: where it is in the tree, and its indent.
#[derive(Clone)]
struct Slice {
    path: Vec<usize>,
    what: Part,
    indent: f32,
}

#[derive(Clone, Copy)]
enum Part {
    /// A widget, whole.
    Whole,
    /// A list's item.
    Item,
    /// A task's own line, without what is nested in it.
    Task,
    /// A table's first row, and its `n`th.
    Head,
    Row(usize),
    /// The room between two parts of a column.
    Gap,
}

/// A slice laid out.
struct Placed {
    y: f32,
    x: f32,
    piece: Arc<Piece>,
}

/// What of a tree is in view: painted, and pressed, where the line it is in is placed.
#[derive(Clone, Default)]
pub struct Shot {
    /// The room all of the tree takes.
    pub size: Vec2,
    parts: Vec<(Vec2, Arc<Piece>)>,
}

impl Shot {
    /// Paint it, the tree's corner at `at`; `pointer`: where the pointer is.
    pub fn paint(&self, painter: &Painter, at: Pos2, sound: &Sound, pointer: Option<Pos2>) {
        for (by, piece) in &self.parts {
            piece.paint(painter, at + *by, sound, pointer);
        }
    }

    /// What a click at `p` does, `p` from the tree's corner.
    pub fn hit(&self, p: Pos2) -> Option<Act> {
        self.parts.iter().find_map(|(by, piece)| piece.hit(p - *by)).map(|h| h.act.clone())
    }

    /// The texts it shows (tests).
    #[cfg(test)]
    pub fn texts(&self) -> Vec<String> {
        self.parts.iter().flat_map(|(_, p)| p.texts()).collect()
    }

    /// Where a click acts, from the tree's corner (tests).
    #[cfg(test)]
    pub fn hits(&self) -> Vec<Hit> {
        let moved = |(by, p): &(Vec2, Arc<Piece>)| {
            p.hits.iter().map(|h| Hit { rect: h.rect.translate(*by), ..h.clone() }).collect::<Vec<_>>()
        };
        self.parts.iter().flat_map(moved).collect()
    }
}

/// A tree laid out, some slices of it a frame.
pub struct Laid {
    widget: Arc<Widget>,
    width: f32,
    slices: Vec<Slice>,
    done: Vec<Placed>,
    /// The height of what is laid out.
    height: f32,
    grids: Vec<(Vec<usize>, Grid)>,
}

/// The widget at `path` in `tree`.
fn at<'a>(tree: &'a Widget, path: &[usize]) -> Option<&'a Widget> {
    path.iter().try_fold(tree, |w, i| match w {
        Widget::Column { children } | Widget::Task { children, .. } => children.get(*i),
        Widget::List { items } => items.get(*i),
        _ => None,
    })
}

impl Laid {
    /// `widget`, to be laid out `width` wide.
    pub(super) fn new(widget: Arc<Widget>, width: f32) -> Laid {
        let mut slices = Vec::new();
        cut(&widget, &mut Vec::new(), 0.0, &mut slices);
        Laid { widget, width, slices, done: Vec::new(), height: 0.0, grids: Vec::new() }
    }

    pub(super) fn widget(&self) -> &Arc<Widget> {
        &self.widget
    }

    /// Lay out some more of it. Answers whether there is more still.
    pub(super) fn go_on(&mut self, m: &mut Maker<'_>) -> bool {
        if self.done.len() >= self.slices.len() {
            return false;
        }
        // Each frame does as much again as is done: a table twice as long takes one frame more.
        let until = (self.done.len() + SLICES).min(self.slices.len());
        let em = m.em();
        for i in self.done.len()..until {
            let Some(slice) = self.slices.get(i).cloned() else { break };
            let x = slice.indent * em;
            let width = (self.width - x).max(LEAST_COLUMN);
            let piece = self.slice(m, &slice, width);
            let y = self.height;
            self.height += piece.size.y;
            self.done.push(Placed { y, x, piece: Arc::new(piece) });
        }
        self.done.len() < self.slices.len()
    }

    fn slice(&mut self, m: &mut Maker<'_>, slice: &Slice, width: f32) -> Piece {
        let widget = Arc::clone(&self.widget);
        let Some(w) = at(&widget, &slice.path) else { return Piece::default() };
        match (slice.what, w) {
            (Part::Whole, w) => m.piece(w, width),
            (Part::Item, w) => m.item(w, width),
            (Part::Task, w) => m.task(w, width),
            (Part::Gap, _) => {
                let gap = m.style(&[]).padding.top;
                Piece { size: vec2(0.0, gap), ..Piece::default() }
            }
            (Part::Head, Widget::Table { columns, rows }) => {
                let grid = m.grid(columns, rows, width);
                let piece = m.table_row(&grid, Row::Head(columns));
                self.grids.push((slice.path.clone(), grid));
                piece
            }
            (Part::Row(n), Widget::Table { rows, .. }) => {
                let grid = self.grids.iter().rev().find(|(p, _)| *p == slice.path).map(|(_, g)| g);
                match (grid, rows.get(n)) {
                    (Some(grid), Some(row)) => m.table_row(grid, Row::Body(row)),
                    _ => Piece::default(),
                }
            }
            _ => Piece::default(),
        }
    }

    /// The room it takes: what isn't laid out yet is guessed from what is.
    pub fn size(&self) -> Vec2 {
        let left = self.slices.len().saturating_sub(self.done.len()) as f32;
        let mean = self.height / (self.done.len().max(1) as f32);
        vec2(self.width, self.height + left * mean)
    }

    /// What of it is within `clip`, its corner at `at`.
    fn within(&self, at: Pos2, clip: Rect) -> impl Iterator<Item = &Placed> {
        let (top, bottom) = (clip.top() - at.y, clip.bottom() - at.y);
        let first = self.done.partition_point(|p| p.y + p.piece.size.y < top);
        self.done.iter().skip(first).take_while(move |p| p.y <= bottom)
    }

    /// Paint what of it is in view, its corner at `at`.
    pub fn paint(&self, painter: &Painter, at: Pos2, sound: &Sound, pointer: Option<Pos2>) {
        for p in self.within(at, painter.clip_rect()) {
            p.piece.paint(painter, at + vec2(p.x, p.y), sound, pointer);
        }
    }

    /// All of what is laid out, to be placed in a note. (A line of a note is cut by the painter, and
    /// what a block shows is bounded: the parts are shared, not copied.)
    pub fn shot(&self) -> Shot {
        Shot { size: self.size(), parts: self.done.iter().map(|p| (vec2(p.x, p.y), Arc::clone(&p.piece))).collect() }
    }

    /// Where a click acts, among what is within `clip`, its corner at `at`: each on the screen.
    pub fn hits(&self, at: Pos2, clip: Rect) -> Vec<Hit> {
        let on_screen = |p: &Placed| {
            let by = at.to_vec2() + vec2(p.x, p.y);
            p.piece.hits.iter().map(move |h| Hit { rect: h.rect.translate(by), ..h.clone() }).collect::<Vec<_>>()
        };
        self.within(at, clip).flat_map(on_screen).collect()
    }

    /// The texts it shows, top to bottom (tests).
    #[cfg(test)]
    pub fn texts(&self) -> Vec<String> {
        self.done.iter().flat_map(|p| p.piece.texts()).collect()
    }
}

/// Cut `widget` (at `path`) into slices.
fn cut(widget: &Widget, path: &mut Vec<usize>, indent: f32, out: &mut Vec<Slice>) {
    let slice = |path: &[usize], what| Slice { path: path.to_vec(), what, indent };
    let each = |children: &[Widget], path: &mut Vec<usize>, indent: f32, gaps: bool, out: &mut Vec<Slice>| {
        for (i, child) in children.iter().enumerate() {
            if gaps && i > 0 {
                out.push(slice(path, Part::Gap));
            }
            path.push(i);
            cut(child, path, indent, out);
            path.pop();
        }
    };
    match widget {
        Widget::Column { children } => each(children, path, indent, !is_list(children), out),
        Widget::Task { children, .. } => {
            out.push(slice(path, Part::Task));
            each(children, path, indent + INDENT, false, out);
        }
        Widget::List { items } => {
            for i in 0..items.len() {
                path.push(i);
                out.push(slice(path, Part::Item));
                path.pop();
            }
        }
        Widget::Table { rows, .. } => {
            out.push(slice(path, Part::Head));
            out.extend((0..rows.len()).map(|n| slice(path, Part::Row(n))));
        }
        _ => out.push(slice(path, Part::Whole)),
    }
}
