//! Embedded searches: a ```` ```query ```` fence shows the notes its query finds (the language
//! of the search pane), in the place of its text, in a box like an embedded note's. A click on
//! a note opens it. Thin: the engine searches; this lays the list out and keeps it until the
//! vault's files change (a search reads the whole vault).
//!
//! An embedded base (a ```` ```base ```` fence, `![[Books.base#View]]`) shows in the same box:
//! its view's name and count, then a line a row, its values side by side; `this` is the note
//! it is in. Its settings are changed in the base's own tab.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::epaint::text::{LayoutJob, TextWrapping};
use egui::{Color32, Galley, Painter, Pos2, Rect, Vec2, pos2, vec2};
use pyrite_engine::Session;
use pyrite_engine::style::{ComputedStyle, Node};

use crate::look::{Look, color, paint_box, tint};

/// Searches kept (the least recently shown go first).
const MAX_CACHED: usize = 16;
/// Most notes listed in a box: its count says how many there are.
const MAX_ROWS: usize = 50;
/// Most notes looked for.
const MAX_FOUND: usize = 200;
/// The room between the rows.
const ROW_GAP: f32 = 2.0;

/// A query's box: the query with its count (or why it can't run), then the notes found.
pub struct Results {
    title: Arc<Galley>,
    /// Each note: its vault path, its name laid out.
    rows: Vec<(String, Arc<Galley>)>,
    style: Arc<ComputedStyle>,
    link: Color32,
    error: bool,
}

impl Results {
    /// The query can't run.
    pub fn is_error(&self) -> bool {
        self.error
    }

    /// The space it takes in `width`.
    pub fn size(&self, width: f32) -> Vec2 {
        let rows: f32 = self.rows.iter().map(|(_, g)| g.size().y + ROW_GAP).sum();
        let pad = self.style.padding.top + self.style.padding.bottom;
        vec2(width, self.title.size().y + ROW_GAP + rows + pad)
    }

    /// Each row's rectangle, in `r`.
    fn rows_in(&self, r: Rect) -> impl Iterator<Item = (Rect, &str, &Arc<Galley>)> {
        let left = r.left() + self.style.padding.left;
        let mut y = r.top() + self.style.padding.top + self.title.size().y + ROW_GAP;
        self.rows.iter().map(move |(path, g)| {
            let row = Rect::from_min_size(pos2(left, y), g.size());
            y += g.size().y + ROW_GAP;
            (row, path.as_str(), g)
        })
    }

    pub fn paint(&self, painter: &Painter, r: Rect) {
        paint_box(painter, r, &self.style);
        let at = r.min + vec2(self.style.padding.left, self.style.padding.top);
        painter.galley(at, Arc::clone(&self.title), tint(self.style.color, &self.style));
        for (row, _, g) in self.rows_in(r) {
            painter.galley(row.min, Arc::clone(g), self.link);
        }
    }

    /// The note under the point `p`, the box being painted in `r`.
    pub fn note_at(&self, r: Rect, p: Pos2) -> Option<&str> {
        self.rows_in(r).find(|(row, ..)| row.contains(p)).map(|(_, path, _)| path)
    }
}

/// The query of a fence's text: its lines are one query.
fn query_of(source: &str) -> String {
    source.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Laid-out queries, by source, width, theme and vault.
#[derive(Default)]
pub struct Queries {
    cache: HashMap<u64, (Arc<Results>, u64)>,
    clock: u64,
}

impl Queries {
    /// The results of a fence's `source`.
    pub fn get(&mut self, ui: &egui::Ui, look: &mut Look, s: &Session, source: &str, width: f32) -> Arc<Results> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        source.hash(&mut h);
        (width.round() as i64).hash(&mut h);
        (look.theme.version(), look.fonts_key(), s.files_version, s.graph.version()).hash(&mut h);
        let key = h.finish();
        self.clock = self.clock.wrapping_add(1);
        if let Some((found, used)) = self.cache.get_mut(&key) {
            *used = self.clock;
            return Arc::clone(found);
        }
        let found = Arc::new(search(ui, look, s, &query_of(source), width));
        if self.cache.len() >= MAX_CACHED
            && let Some(old) = self.cache.iter().min_by_key(|(_, (_, u))| *u).map(|(k, _)| *k)
        {
            self.cache.remove(&old);
        }
        self.cache.insert(key, (Arc::clone(&found), self.clock));
        found
    }
}

/// Where an embedded base comes from.
pub enum BaseSource<'a> {
    /// A ```base fence's YAML.
    Yaml(&'a str),
    /// A `.base` file.
    File(&'a std::path::Path),
}

impl Queries {
    /// The rows of an embedded base's view (`None`: its first), shown for the note `this`.
    pub fn base(
        &mut self,
        ui: &egui::Ui,
        look: &mut Look,
        s: &Session,
        source: BaseSource,
        view: Option<&str>,
        width: f32,
    ) -> Arc<Results> {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        match &source {
            BaseSource::Yaml(y) => ("yaml", *y).hash(&mut h),
            BaseSource::File(p) => ("file", p).hash(&mut h),
        }
        (view, s.tab.path.as_deref()).hash(&mut h);
        (width.round() as i64).hash(&mut h);
        (look.theme.version(), look.fonts_key(), s.files_version, s.graph.version()).hash(&mut h);
        let key = h.finish();
        self.clock = self.clock.wrapping_add(1);
        if let Some((found, used)) = self.cache.get_mut(&key) {
            *used = self.clock;
            return Arc::clone(found);
        }
        let found = Arc::new(base_rows(ui, look, s, source, view, width));
        if self.cache.len() >= MAX_CACHED
            && let Some(old) = self.cache.iter().min_by_key(|(_, (_, u))| *u).map(|(k, _)| *k)
        {
            self.cache.remove(&old);
        }
        self.cache.insert(key, (Arc::clone(&found), self.clock));
        found
    }
}

/// A base's view as text, for a canvas card: its name and count, then a line a row (`this`:
/// the board's file).
pub fn base_text(s: &Session, file: &str, view: Option<&str>) -> String {
    let Some(root) = s.vault_root.as_ref() else { return String::new() };
    let opened = pyrite_engine::bases::BaseView::open(&s.access, &root.join(file));
    let base = match opened {
        Ok(b) => match b.error {
            None => b.base,
            Some(e) => return e,
        },
        Err(e) => return e.to_string(),
    };
    let this = s.tab.canvas.as_ref().map(|c| c.path.as_path());
    let r = pyrite_engine::cmd::bases::embedded(s, &base, view, this);
    let name = base.views.get(r.view).map(|v| v.name.clone()).unwrap_or_default();
    let count = pyrite_i18n::fill(pyrite_i18n::trn("{n} result", "{n} results", r.total as u64), &[("n", &r.total)]);
    let mut lines = vec![format!("{name} · {count}")];
    lines.extend(r.rows().take(MAX_ROWS).map(|row| format!("• {}", row_text(&r, row))));
    lines.join("\n")
}

/// A row's values side by side: a note's name without `.md`, then the other cells.
fn row_text(r: &pyrite_engine::bases::Results, row: &pyrite_engine::bases::run::Row) -> String {
    let parts: Vec<String> = r
        .columns
        .iter()
        .zip(&row.cells)
        .filter_map(|(c, cell)| {
            let v = cell.as_ref().ok()?;
            let t = match c.key.as_str() {
                "file.name" => pyrite_engine::bases::value::file_basename(&row.path).to_string(),
                _ => v.display(),
            };
            (!t.is_empty()).then_some(t)
        })
        .collect();
    if parts.is_empty() {
        pyrite_engine::bases::value::file_basename(&row.path).to_string()
    } else {
        parts.join("  ·  ")
    }
}

fn base_rows(
    ui: &egui::Ui,
    look: &mut Look,
    s: &Session,
    source: BaseSource,
    view: Option<&str>,
    width: f32,
) -> Results {
    let style = look.style(&[crate::editor::EDITOR, Node::with("figure", &["note"])]);
    let link_style = look.style(&[crate::editor::EDITOR, Node::new("p"), Node::new("a")]);
    let wrap = (width - style.padding.left - style.padding.right).max(20.0);
    let lay_out = |look: &Look, text: &str, st: &ComputedStyle| {
        let format = egui::TextFormat { font_id: look.font(st), color: color(st.color), ..Default::default() };
        let mut job = LayoutJob::single_section(text.to_string(), format);
        job.wrap = TextWrapping { max_width: wrap, max_rows: 1, ..Default::default() };
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let base = match source {
        BaseSource::Yaml(y) => pyrite_engine::bases::Base::parse(y),
        BaseSource::File(p) => pyrite_engine::bases::BaseView::open(&s.access, p)
            .map_err(|e| e.to_string())
            .and_then(|b| b.error.map_or(Ok(b.base), Err)),
    };
    let (title, rows, error) = match base {
        Ok(base) => {
            let r = pyrite_engine::cmd::bases::embedded(s, &base, view, s.tab.path.as_deref());
            let name = base.views.get(r.view).map(|v| v.name.clone()).unwrap_or_default();
            let rows = r
                .rows()
                .take(MAX_ROWS)
                .map(|row| (row.path.to_string(), lay_out(look, &row_text(&r, row), &link_style)))
                .collect();
            let count =
                pyrite_i18n::fill(pyrite_i18n::trn("{n} result", "{n} results", r.total as u64), &[("n", &r.total)]);
            let err = r.errors.first().map(|e| format!(" · {e}")).unwrap_or_default();
            (format!("{name} · {count}{err}"), rows, false)
        }
        Err(e) => (e, Vec::new(), true),
    };
    let title = lay_out(look, &title, &style);
    Results { title, rows, link: tint(link_style.color, &link_style), style, error }
}

/// Run a query and lay its results out. The note the fence is in is left out: its own query
/// is in its text, so it would always find itself.
fn search(ui: &egui::Ui, look: &mut Look, s: &Session, query: &str, width: f32) -> Results {
    let style = look.style(&[crate::editor::EDITOR, Node::with("figure", &["note"])]);
    let link_style = look.style(&[crate::editor::EDITOR, Node::new("p"), Node::new("a")]);
    let wrap = (width - style.padding.left - style.padding.right).max(20.0);
    let lay_out = |look: &Look, text: &str, st: &ComputedStyle| {
        let format = egui::TextFormat { font_id: look.font(st), color: color(st.color), ..Default::default() };
        let mut job = LayoutJob::single_section(text.to_string(), format);
        job.wrap = TextWrapping { max_width: wrap, ..Default::default() };
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let found = pyrite_engine::cmd::search::search(s, query, false, MAX_FOUND);
    let (title, rows, error) = match &found {
        Ok(r) => {
            let notes = r.get("results").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let others: Vec<_> =
                notes.iter().filter(|n| n.get("active").and_then(|a| a.as_bool()) != Some(true)).collect();
            let rows = others
                .iter()
                .take(MAX_ROWS)
                .filter_map(|n| {
                    let path = n.get("path")?.as_str()?.to_string();
                    let name = n.get("name")?.as_str()?;
                    Some((path, lay_out(look, name, &link_style)))
                })
                .collect();
            (format!("{query} · {}", others.len()), rows, false)
        }
        Err(e) => (format!("{query} · {e}"), Vec::new(), true),
    };
    let title = lay_out(look, &title, &style);
    Results { title, rows, link: tint(link_style.color, &link_style), style, error }
}
