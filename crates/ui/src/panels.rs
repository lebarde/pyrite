//! The side panels' other views: search (left), tags (left), outline (right) and properties
//! (right), and the row of buttons that switches a panel's view (`workspace.show*`). Thin:
//! each view reads a command's answer or the session's note and asks for commands; colours
//! and spacing come from the theme's `sidebar` nodes (and `mark` for search hits).

use egui::epaint::text::TextWrapping;
use egui::{Sense, vec2};
use pyrite_engine::embeddings::search as meaning;
use pyrite_engine::extend::Side;
use pyrite_engine::names::Name;
use pyrite_engine::style::{Node, State};
use pyrite_engine::{LeftView, RightView, Session};
use pyrite_i18n::{fill, tr, trn};
use serde_json::{Value, json};

use crate::at;
use crate::look::{Look, color, paint_box, tint};
use crate::shell::{Ask, BACKLINKS, EXPLORER, row};

/// Between a panel's view buttons.
const BUTTON_GAP: f32 = 4.0;
/// A panel's view button, and the least it shrinks to before its row wraps.
const BUTTON_SIDE: f32 = 26.0;
const BUTTON_SIDE_LEAST: f32 = 21.0;

/// The view buttons of a panel: (command, icon, active).
pub fn switcher(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    panel: Node<'static>,
    views: &[(&'static str, bool)],
) -> Option<Ask> {
    let mut ask = None;
    // A little smaller rather than one button alone on a second row (the right panel's eight
    // at its narrowest); a finger's size is kept (`Look::target`).
    let n = views.len().max(1) as f32;
    let side = ((ui.available_width() + BUTTON_GAP) / n - BUTTON_GAP).clamp(BUTTON_SIDE_LEAST, BUTTON_SIDE);
    ui.horizontal_wrapped(|ui| {
        // Close together, and wrapped: a panel's buttons never widen it, which narrows the note.
        ui.spacing_mut().item_spacing.x = BUTTON_GAP;
        for &(id, on) in views {
            let Some(spec) = s.registry().get(id) else { continue };
            let button = crate::button::IconButton::new(panel, spec.icon, tr(spec.label), side);
            if button.key(s.shortcut(spec)).on(Some(on)).show(ui, look).clicked() && !on {
                ask = Some(Ask::Run(id, json!({})));
            }
        }
    });
    ui.add_space(4.0);
    ask
}

/// A panel's square button: its icon in the theme's `button` (`.is-active` when `on` is
/// `Some(true)`, a toggle for the accessibility tree when it is `Some`), its label and
/// shortcut on hover.
pub fn icon_button(
    ui: &mut egui::Ui,
    look: &mut Look,
    panel: Node<'static>,
    icon: &str,
    label: &str,
    key: &str,
    on: Option<bool>,
) -> egui::Response {
    crate::button::IconButton::new(panel, icon, label, BUTTON_SIDE).key(key).on(on).show(ui, look)
}

/// A panel's search field, drawn from the theme's `sidebar input` (`:focus` while typing in
/// it): its box, a magnifier in its left padding, the text in its font.
pub fn search_field(ui: &mut egui::Ui, look: &mut Look, text: &mut String, hint: &str) -> egui::Response {
    let id = ui.make_persistent_id("panel-search");
    let focused = ui.memory(|m| m.has_focus(id));
    let st = look.style_of(id, &[EXPLORER, Node::new("input").state(if focused { State::FOCUS } else { 0 })]);
    let font = look.font(&st);
    let row = ui.fonts_mut(|f| f.row_height(&font));
    let room = crate::look::inset(&st);
    let h = row + f32::from(room.top) + f32::from(room.bottom);
    let rect = egui::Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), h));
    paint_box(ui.painter(), rect, &st);
    let faint = look.style(&[EXPLORER, Node::new("item"), Node::with("span", &["hint"])]);
    let side = (st.font_size * 1.1).min(f32::from(room.left) - 6.0).max(8.0);
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + st.border_width.left + 6.0 + side / 2.0, rect.center().y),
        vec2(side, side),
    );
    crate::icons::paint("search", ui.painter(), icon, tint(faint.color, &faint));
    let edit = crate::mirror::field(egui::TextEdit::singleline(text))
        .id(id)
        // The box is painted above; the text keeps to its padding.
        .frame(egui::Frame::NONE.inner_margin(room))
        .font(font)
        .text_color(color(st.color))
        .hint_text(hint)
        .desired_width(f32::INFINITY);
    let resp = ui.put(rect, edit);
    ui.add_space(4.0);
    resp
}

/// The left panel's buttons.
pub fn left_switcher(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
    let v = s.workspace.left_view;
    let mut views = vec![
        ("workspace.showFiles", v == LeftView::Files),
        ("workspace.showSearch", v == LeftView::Search),
        ("workspace.showTags", v == LeftView::Tags),
        ("workspace.showBookmarks", v == LeftView::Bookmarks),
    ];
    views.extend(extensions(s, Side::Left, |id| v == LeftView::Extension(id)));
    switcher(ui, look, s, EXPLORER, &views)
}

/// The modules' views of a panel, after its own: each one's command, and whether it shows.
fn extensions(s: &Session, side: Side, shown: impl Fn(Name) -> bool) -> impl Iterator<Item = (&'static str, bool)> {
    pyrite_engine::cmd::plugins::views(s, side).into_iter().map(move |id| (id, shown(Name(id))))
}

/// A module's view, by the command that shows it.
pub fn extension(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    drawings: &mut crate::widgets::Drawings,
    panel: Node<'static>,
    id: &str,
) -> Option<Ask> {
    let subject = pyrite_engine::plugins::Subject::View { id: id.to_string() };
    let widget = drawings.tree(ui.ctx(), s, subject, s.open_note())?;
    let area = egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]);
    let asked = crate::kinetic::show(ui, area, |ui| drawings.show(ui, look, s, panel, &widget)).inner;
    asked.map(|(act, new_tab)| Ask::Widget(act, new_tab))
}

/// The right panel's buttons.
pub fn right_switcher(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
    let v = s.workspace.right_view;
    let mut views = vec![
        ("workspace.showBacklinks", v == RightView::Backlinks),
        ("workspace.showOutline", v == RightView::Outline),
        ("workspace.showProperties", v == RightView::Properties),
        ("workspace.showOutgoing", v == RightView::Outgoing),
        ("workspace.showRelated", v == RightView::Related),
        ("workspace.showLocalGraph", v == RightView::LocalGraph),
        ("workspace.showFootnotes", v == RightView::Footnotes),
        ("workspace.showChat", v == RightView::Chat),
    ];
    // A window without an assistant doesn't offer the chat, last of them.
    views.truncate(views.len() - usize::from(!s.chat.available));
    views.extend(extensions(s, Side::Right, |id| v == RightView::Extension(id)));
    switcher(ui, look, s, BACKLINKS, &views)
}

/// A faint line in a panel: `text`, already in the user's language (the caller's `tr`, which
/// the i18n gate reads; a text typed by the user stays as typed).
pub(crate) fn hint(ui: &mut egui::Ui, look: &mut Look, panel: Node<'static>, text: &str) {
    let faint = look.style(&[panel, Node::with("span", &["hint"])]);
    ui.label(egui::RichText::new(text).color(color(faint.color)).font(look.font(&faint)));
}

/// Seconds without a change before the search pane searches again.
pub const SEARCH_PAUSE: f64 = 0.25;
/// Most notes near in meaning shown under those the words found.
const NEAR_SHOWN: usize = 8;
/// So many notes found by their words leave the others in view under them.
const FEW: usize = 3;

/// What search results depend on: the query, the vault's files and index, the open note, and
/// the pane's options (order, context, explanation).
type SearchKey =
    (String, u64, u64, usize, bool, (&'static str, bool, bool, bool, Option<pyrite_engine::model::VaultPath>));

/// The search pane: a query field (`search.global`'s language), then each matching note and
/// its lines, the hits highlighted. Searched again when the query, the vault or the open note
/// changes, once typing pauses for [`SEARCH_PAUSE`] (a search reads the whole vault: too much for
/// every keystroke).
#[derive(Default)]
pub struct SearchPane {
    query: String,
    /// What the results were computed for.
    key: Option<SearchKey>,
    /// A change not searched yet, and when it was first seen.
    waiting: Option<(SearchKey, f64)>,
    results: Vec<Value>,
    /// The query explained, when the pane's option asks (`search.setExplain`).
    explain: Option<Value>,
    error: Option<String>,
    /// The session's query last seen (`workspace.showSearch {"query"}` sets it).
    seen: String,
    focus: bool,
    /// The replace row is open, with what replaces the query's hits.
    replacing: bool,
    replacement: String,
    /// The height of each line of the results drawn so far (by note and line), at
    /// `heights_width`: a line out of view takes its place without being laid out.
    heights: std::collections::HashMap<(usize, usize), f32>,
    heights_width: f32,
    /// The notes near in meaning are to be brought in view.
    to_meaning: bool,
}

impl SearchPane {
    /// Put the caret in the query field at the next frame.
    pub fn focus(&mut self) {
        self.focus = true;
    }

    /// The notes found (tests).
    pub fn results(&self) -> &[Value] {
        &self.results
    }

    /// What replaces the hits, and the button that asks to, while the row is open.
    fn replace_row(&mut self, ui: &mut egui::Ui, look: &mut Look) -> Option<Ask> {
        if !self.replacing {
            return None;
        }
        let field = look.style(&[EXPLORER, Node::new("input")]);
        crate::look::frame(&field).show(ui, |ui| {
            let edit = crate::mirror::field(egui::TextEdit::singleline(&mut self.replacement)).frame(egui::Frame::NONE);
            ui.add(edit.hint_text(tr("Replace with")).font(look.font(&field)).desired_width(f32::INFINITY));
        });
        // (With nothing to put instead, a stray Enter in the dialog would delete every match:
        // agents can ask for that, the window doesn't offer it.)
        let can = !self.replacement.is_empty();
        let replace = ui.add_enabled(can, egui::Button::new(tr("Replace all"))).clicked();
        replace.then(|| Ask::Replace(self.query.clone(), self.replacement.clone()))
    }

    /// Show it; what the person asks of the window comes back.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> Option<Ask> {
        let (at_once, step) = self.field(ui, look, s);
        self.search_when_due(ui, s, at_once);
        if self.query.trim().is_empty() {
            return self.recent(ui, look, s).or(step);
        }
        let mut ask = self.options_row(ui, look, s).or(step);
        if let Some(e) = &self.explain {
            explanation(ui, look, e);
        }
        let near = self.near_in_meaning(s);
        if self.results.is_empty() {
            hint(
                ui,
                look,
                EXPLORER,
                if self.error.is_some() { tr("Type a word to look for") } else { tr("No matches") },
            );
            if let Some(a) = self.results_list(ui, look, s, &near) {
                remember(s, &self.query);
                ask = Some(a);
            }
            return ask;
        }
        let lines: usize = self.results.iter().map(|r| at(r, "matches").as_array().map_or(0, Vec::len)).sum();
        ui.horizontal(|ui| {
            let notes = self.results.len();
            let notes = fill(trn("{n} note", "{n} notes", notes as u64), &[("n", &notes)]);
            let lines = fill(trn("{n} line", "{n} lines", lines as u64), &[("n", &lines)]);
            hint(ui, look, EXPLORER, &format!("{notes} · {lines}"));
            ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
                let label = tr("Replace in Vault");
                if icon_button(ui, look, EXPLORER, "replace", label, "", Some(self.replacing)).clicked() {
                    self.replacing = !self.replacing;
                }
            });
        });
        if let Some(a) = self.replace_row(ui, look) {
            ask = Some(a);
        }
        // They are under the notes the words found: out of view when these are many.
        if !near.is_empty() && self.results.len() > FEW && ui.link(tr("Near in Meaning")).clicked() {
            self.to_meaning = true;
        }
        if let Some(a) = self.results_list(ui, look, s, &near) {
            ask = Some(a);
        }
        // A result opened: the query is kept among the recent searches.
        if matches!(ask, Some(Ask::Open(_) | Ask::OpenInNewTab(_) | Ask::Find(..))) {
            remember(s, &self.query);
        }
        ask
    }

    /// The query's field, and where it looks: whether to search at once (a query given from
    /// outside, a first time), and what Enter or the scope's × asked.
    fn field(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> (bool, Option<Ask>) {
        // A query given from outside (`workspace.showSearch`) is searched at once.
        let mut at_once = self.key.is_none();
        if s.search_query != self.seen {
            self.seen.clone_from(&s.search_query);
            self.query.clone_from(&s.search_query);
            self.focus = true;
            at_once = true;
        }
        let edit = search_field(ui, look, &mut self.query, tr("Search: words, \"phrase\", -word, path:, tag:"));
        if std::mem::take(&mut self.focus) {
            edit.request_focus();
        }
        if edit.changed() {
            s.search_query.clone_from(&self.query);
            self.seen.clone_from(&self.query);
        }
        // Enter keeps the query among the recent searches and goes to the next match (Shift:
        // the previous one), as F3 and Shift+F3 do.
        let mut step = None;
        if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            remember(s, &self.query);
            if !self.query.trim().is_empty() {
                let back = ui.input(|i| i.modifiers.shift);
                step = Some(Ask::Run(if back { "search.previous" } else { "search.next" }, json!({})));
            }
        }
        // Where it looks: one note (Mod+F), until widened to the vault.
        if let Some(file) = s.search_file.clone() {
            ui.horizontal(|ui| {
                hint(ui, look, EXPLORER, &fill(tr("In {note}"), &[("note", &file.note_name())]));
                if icon_button(ui, look, EXPLORER, "x", tr("Search the Whole Vault"), "", None).clicked() {
                    step = Some(Ask::Run("search.setScope", json!({})));
                }
            });
        }
        (at_once, step)
    }

    /// Search again when what is searched changed (the query, the vault, the note, an option):
    /// `at_once`, or once the query stayed the same for a pause while it is typed.
    fn search_when_due(&mut self, ui: &egui::Ui, s: &mut Session, mut at_once: bool) {
        let o = &s.options.search;
        let shape = (o.sort.as_str(), o.context, o.explain, o.words_only, s.search_file.clone());
        // An option changed: searched again at once.
        if self.key.as_ref().is_some_and(|k| k.5 != shape) {
            at_once = true;
        }
        let key = (self.query.clone(), s.files_version, s.graph.version(), s.tab.doc.blocks.len(), s.tab.dirty, shape);
        let now = ui.input(|i| i.time);
        let due = if self.key.as_ref() == Some(&key) {
            self.waiting = None;
            false
        } else if at_once {
            true
        } else {
            // Wait until the key has stayed the same for a pause.
            let since = match &self.waiting {
                Some((k, t)) if *k == key => *t,
                _ => now,
            };
            self.waiting = Some((key.clone(), since));
            let waited = now - since;
            if waited < SEARCH_PAUSE {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(SEARCH_PAUSE - waited));
            }
            waited >= SEARCH_PAUSE
        };
        if due {
            self.waiting = None;
            self.key = Some(key);
            self.error = None;
            self.heights.clear();
            self.explain = None;
            self.results = if self.query.trim().is_empty() {
                Vec::new()
            } else {
                let only = s.search_file.as_ref().map(|f| f.as_str().to_string());
                match s.run("search.global", &json!({"query": self.query, "file": only})) {
                    Ok(r) => {
                        self.explain = r.get("explain").cloned();
                        at(&r, "results").as_array().cloned().unwrap_or_default()
                    }
                    Err(e) => {
                        self.error = Some(e.to_string());
                        Vec::new()
                    }
                }
            };
            // By meaning too, which comes a moment later (`near_in_meaning`).
            let status = s.status.clone();
            if self.error.is_none() && meaning::is_for(s, &self.query) {
                let _ = s.run("search.meaning", &json!({"query": self.query}));
                s.status = status;
            }
            // A failed search is no news for the status bar.
            if self.error.is_some() {
                s.status.clear();
            }
        }
    }

    /// The notes found, each with its lines (only those in view drawn: a line out of view takes
    /// the height it had); what a click asks.
    fn results_list(
        &mut self,
        ui: &mut egui::Ui,
        look: &mut Look,
        s: &Session,
        near: &[(String, String)],
    ) -> Option<Ask> {
        let mut ask = None;
        let collapsed = s.options.search.collapsed;
        let context = s.options.search.context;
        let mark = look.style(&[crate::editor::EDITOR, Node::new("p"), Node::new("mark")]);
        let item = look.style(&[EXPLORER, Node::new("item")]);
        let to_meaning = std::mem::take(&mut self.to_meaning);
        let heights = &mut self.heights;
        let heights_width = &mut self.heights_width;
        // A line not measured yet: one row of the snippets' font.
        let one_row = look.font(&item).size * 0.9 * 1.3 + 6.0;
        crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            let w = ui.available_width();
            if *heights_width != w {
                heights.clear();
                *heights_width = w;
            }
            for (ri, r) in self.results.iter().enumerate() {
                let path = at(r, "path").as_str().unwrap_or("");
                let name = at(r, "name").as_str().unwrap_or("");
                let matches = at(r, "matches").as_array().map_or(&[][..], Vec::as_slice);
                let count = if matches.is_empty() { String::new() } else { matches.len().to_string() };
                let resp = row(ui, look, EXPLORER, &["note"], 0.0, name, &count, None);
                if let Some(new_tab) = crate::shell::opens(&resp) {
                    let path = path.to_string();
                    ask = Some(if new_tab { Ask::OpenInNewTab(path) } else { Ask::Open(path) });
                }
                let shown = if collapsed { 0 } else { 8 };
                for (mi, m) in matches.iter().take(shown).enumerate() {
                    // Out of view (most of 200 notes' lines): its place only.
                    let h = heights.get(&(ri, mi)).copied().unwrap_or(one_row);
                    if !ui.is_rect_visible(egui::Rect::from_min_size(ui.cursor().min, vec2(w, h))) {
                        ui.allocate_exact_size(vec2(w, h), Sense::hover());
                        continue;
                    }
                    let text = at(m, "text").as_str().unwrap_or("");
                    let block = at(m, "block").as_u64().unwrap_or(0) as usize;
                    let ranges: Vec<(usize, usize)> = at(m, "ranges")
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|r| Some((r.get(0)?.as_u64()? as usize, r.get(1)?.as_u64()? as usize)))
                        .collect();
                    let resp = if context {
                        context_row(ui, look, &item, &mark, m, text, &ranges)
                    } else {
                        snippet_row(ui, look, &item, &mark, text, &ranges)
                    };
                    heights.insert((ri, mi), resp.rect.height());
                    if let Some(new_tab) = crate::shell::opens(&resp) {
                        ask = Some(Ask::Find(path.to_string(), block, new_tab));
                    }
                }
                ui.add_space(4.0);
            }
            if let Some(a) = meaning_rows(ui, look, s, near, to_meaning) {
                ask = Some(a);
            }
        });
        ask
    }

    /// The notes near in meaning that the words didn't find, and how each begins.
    fn near_in_meaning(&self, s: &Session) -> Vec<(String, String)> {
        let found = meaning::found(s, &self.query).filter(|_| meaning::is_for(s, &self.query));
        let is_new = |path: &str| !self.results.iter().any(|r| at(r, "path").as_str() == Some(path));
        let notes = found.map_or(&[][..], |f| &f.notes);
        let new = notes.iter().filter(|n| is_new(&n.path)).take(NEAR_SHOWN);
        new.map(|n| (n.path.clone(), n.begins.clone())).collect()
    }

    /// The pane's options over the results: the order, the query explained, the lines
    /// collapsed, more context, the results copied (`search.set*`, `search.copyResults`).
    fn options_row(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        let o = &s.options.search;
        let mut ask = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let button = icon_button(ui, look, EXPLORER, "sort", tr("Change Sort Order"), "", None);
            let current = o.sort.as_str();
            crate::menu::show(egui::Popup::menu(&button), |ui| {
                for (label, order) in crate::shell::search_sorts() {
                    if ui.selectable_label(order == current, tr(label)).clicked() {
                        ask = Some(Ask::Run("search.setSort", json!({"order": order})));
                    }
                }
            });
            let toggles = [
                ("search.setExplain", "info", "Explain Search Term", o.explain),
                ("search.setCollapsed", "fold-all", "Collapse Results", o.collapsed),
                ("search.setContext", "eye", "Show More Context", o.context),
                ("search.setIgnoreAccents", "type", "Ignore Accents", o.ignore_accents),
            ];
            // (Without a model, there is nothing to turn.)
            let by_meaning =
                s.embedding_model().map(|_| ("search.setMeaning", "map", "Search by Meaning", !o.words_only));
            for (id, icon, label, on) in toggles.into_iter().chain(by_meaning) {
                if icon_button(ui, look, EXPLORER, icon, tr(label), "", Some(on)).clicked() {
                    ask = Some(Ask::Run(id, json!({"value": !on})));
                }
            }
            if !self.results.is_empty() {
                if icon_button(ui, look, EXPLORER, "copy", tr("Copy Search Results"), "", None).clicked() {
                    ask = Some(Ask::Run("search.copyResults", json!({"query": self.query})));
                }
                // From match to match in the notes (F3, Shift+F3).
                if icon_button(ui, look, EXPLORER, "arrow-up", tr("Find Previous"), "", None).clicked() {
                    ask = Some(Ask::Run("search.previous", json!({})));
                }
                if icon_button(ui, look, EXPLORER, "arrow-down", tr("Find Next"), "", None).clicked() {
                    ask = Some(Ask::Run("search.next", json!({})));
                }
            }
        });
        ask
    }

    /// With nothing typed: the recent searches; a click searches again.
    fn recent(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> Option<Ask> {
        if s.options.search.recent.is_empty() {
            return None;
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            hint(ui, look, EXPLORER, tr("Recent Searches"));
            ui.with_layout(crate::mirror::toward_end(egui::Align::Center), |ui| {
                if icon_button(ui, look, EXPLORER, "x", tr("Clear"), "", None).clicked() {
                    let _ = s.run("search.recent", &json!({"clear": true}));
                }
            });
        });
        let mut chosen = None;
        for q in &s.options.search.recent {
            if row(ui, look, EXPLORER, &["note"], 0.0, q, "", None).clicked() {
                chosen = Some(q.clone());
            }
        }
        if let Some(q) = chosen {
            self.query.clone_from(&q);
            self.seen.clone_from(&q);
            s.search_query = q;
            self.focus = true;
        }
        None
    }
}

/// The notes near in meaning, under those the words found; how far the model is when it reads the vault first, or what
/// went wrong.
fn meaning_rows(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    near: &[(String, String)],
    bring: bool,
) -> Option<Ask> {
    if s.embeddings.is_sought()
        && let Some((done, all)) = s.embeddings.reading.filter(|(_, all)| *all > 0)
    {
        ui.add_space(6.0);
        hint(ui, look, EXPLORER, &fill(tr("The model reads the notes: {n} of {all}"), &[("n", &done), ("all", &all)]));
    }
    if near.is_empty() {
        return None;
    }
    let item = look.style(&[EXPLORER, Node::new("item")]);
    let mark = look.style(&[crate::editor::EDITOR, Node::new("p"), Node::new("mark")]);
    ui.add_space(6.0);
    let top = ui.cursor().min;
    hint(ui, look, EXPLORER, tr("Near in Meaning"));
    if bring {
        ui.scroll_to_rect(egui::Rect::from_min_size(top, vec2(1.0, 1.0)), Some(egui::Align::Min));
    }
    let mut ask = None;
    for (path, begins) in near {
        let name = path.rsplit('/').next().unwrap_or(path);
        let mut opened = crate::shell::opens(&row(
            ui,
            look,
            EXPLORER,
            &["note"],
            0.0,
            name.strip_suffix(".md").unwrap_or(name),
            "",
            None,
        ));
        if !s.options.search.collapsed && !begins.is_empty() {
            opened = crate::shell::opens(&snippet_row(ui, look, &item, &mark, begins, &[])).or(opened);
        }
        if let Some(new_tab) = opened {
            ask = Some(if new_tab { Ask::OpenInNewTab(path.clone()) } else { Ask::Open(path.clone()) });
        }
        ui.add_space(4.0);
    }
    ask
}

/// The query kept among the recent searches (`search.recent`), best effort.
fn remember(s: &mut Session, query: &str) {
    if !query.trim().is_empty() {
        let _ = s.run("search.recent", &json!({"add": query}));
    }
}

/// The query explained in words (`search.global`'s `explain`), one line per part, indented
/// by depth.
fn explanation(ui: &mut egui::Ui, look: &mut Look, tree: &Value) {
    let mut lines = Vec::new();
    explain_lines(tree, 0, &mut lines);
    let faint = look.style(&[EXPLORER, Node::with("span", &["hint"])]);
    let font = look.font(&faint);
    ui.add_space(4.0);
    for (depth, text) in lines.iter().take(200) {
        ui.horizontal(|ui| {
            ui.add_space(4.0 + 14.0 * (*depth).min(8) as f32);
            ui.add(egui::Label::new(egui::RichText::new(text).color(color(faint.color)).font(font.clone())).wrap());
        });
    }
    ui.add_space(4.0);
}

/// The lines of an explanation: a group's words, then its parts one level in.
fn explain_lines(node: &Value, depth: usize, out: &mut Vec<(usize, String)>) {
    if depth > 32 {
        return;
    }
    let value = at(node, "value").as_str().unwrap_or("");
    let line = match at(node, "op").as_str().unwrap_or("") {
        "all" => tr("Match all of:").to_string(),
        "any" => tr("Match any of:").to_string(),
        "not" => tr("Do not match:").to_string(),
        "text" => pyrite_i18n::fill(tr("Match text {value}"), &[("value", &value)]),
        "path" => pyrite_i18n::fill(tr("Match path {value}"), &[("value", &value)]),
        "file" => pyrite_i18n::fill(tr("Match file name {value}"), &[("value", &value)]),
        "tag" => pyrite_i18n::fill(tr("Match tag {value}"), &[("value", &value)]),
        "line" => tr("Match within one line:").to_string(),
        "block" => tr("Match within one block:").to_string(),
        "section" => tr("Match within one section:").to_string(),
        "task" => tr("Match within one task:").to_string(),
        "taskTodo" => tr("Match within one task to do:").to_string(),
        "taskDone" => tr("Match within one completed task:").to_string(),
        "property" => {
            let name = at(node, "name").as_str().unwrap_or("");
            pyrite_i18n::fill(tr("Match the property {name}"), &[("name", &name)])
        }
        _ => return,
    };
    let line = if at(node, "caseSensitive").as_bool() == Some(true) {
        format!("{line} {}", tr("(case sensitive)"))
    } else {
        line
    };
    out.push((depth, line));
    for child in at(node, "children").as_array().into_iter().flatten() {
        explain_lines(child, depth + 1, out);
    }
}

/// A matching line with more context: the line before and the line after, fainter, around it.
fn context_row(
    ui: &mut egui::Ui,
    look: &mut Look,
    item: &pyrite_engine::style::ComputedStyle,
    mark: &pyrite_engine::style::ComputedStyle,
    m: &Value,
    text: &str,
    ranges: &[(usize, usize)],
) -> egui::Response {
    let faint = look.style(&[EXPLORER, Node::with("span", &["hint"])]);
    let font = {
        let mut f = look.font(item);
        f.size *= 0.85;
        f
    };
    let side = |ui: &mut egui::Ui, key: &str| {
        if let Some(t) = m.get(key).and_then(Value::as_str) {
            ui.horizontal(|ui| {
                ui.add_space(18.0);
                ui.add(
                    egui::Label::new(egui::RichText::new(t).color(color(faint.color)).font(font.clone())).truncate(),
                );
            });
        }
    };
    let top = ui.cursor().min;
    side(ui, "before");
    let mut resp = snippet_row_rows(ui, look, item, mark, text, ranges, 6);
    side(ui, "after");
    resp.rect = egui::Rect::from_min_max(top, egui::pos2(resp.rect.max.x, ui.cursor().min.y));
    resp
}

/// One matching line, its hits on the `mark` background, wrapped to two rows at most.
pub(crate) fn snippet_row(
    ui: &mut egui::Ui,
    look: &mut Look,
    item: &pyrite_engine::style::ComputedStyle,
    mark: &pyrite_engine::style::ComputedStyle,
    text: &str,
    ranges: &[(usize, usize)],
) -> egui::Response {
    snippet_row_rows(ui, look, item, mark, text, ranges, 2)
}

/// [`snippet_row`], wrapped to `rows` rows at most.
fn snippet_row_rows(
    ui: &mut egui::Ui,
    look: &mut Look,
    item: &pyrite_engine::style::ComputedStyle,
    mark: &pyrite_engine::style::ComputedStyle,
    text: &str,
    ranges: &[(usize, usize)],
    rows: usize,
) -> egui::Response {
    let font = {
        let mut f = look.font(item);
        f.size *= 0.9;
        f
    };
    let fg = tint(item.color, item).gamma_multiply(0.85);
    let hit_bg = tint(mark.background, mark);
    let mut job = crate::editor::snippet_job(look, text, font.size, ranges, hit_bg);
    // Panel text: the snippet's runs a little fainter than the rows' names.
    for section in &mut job.sections {
        let c = &mut section.format.color;
        *c = if *c == egui::Color32::PLACEHOLDER { fg } else { c.gamma_multiply(0.85) };
    }
    let w = ui.available_width();
    job.wrap = TextWrapping {
        max_width: (w - 22.0).max(40.0),
        max_rows: rows,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let h = galley.size().y + 6.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let state = if resp.hovered() { State::HOVER } else { 0 };
    let style = look.style_of(resp.id, &[EXPLORER, Node::new("item").state(state)]);
    paint_box(ui.painter(), rect, &style);
    ui.painter().galley(rect.min + vec2(18.0, 3.0), galley, fg);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// The tags pane: every tag with its number of notes, nested tags under their parent; a click
/// searches for the tag.
#[derive(Default)]
pub struct TagsPane {
    key: Option<u64>,
    tags: Vec<(String, u64)>,
}

impl TagsPane {
    /// Show it; what the person asks of the window comes back.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> Option<Ask> {
        if self.key != Some(s.graph.version()) {
            self.key = Some(s.graph.version());
            self.tags = s
                .run("search.tags", &json!({}))
                .ok()
                .and_then(|r| at(&r, "counts").as_array().cloned())
                .unwrap_or_default()
                .iter()
                .filter_map(|t| Some((at(t, "tag").as_str()?.to_string(), at(t, "count").as_u64()?)))
                .collect();
        }
        if self.tags.is_empty() {
            hint(
                ui,
                look,
                EXPLORER,
                if s.vault_root.is_some() { tr("No tags yet: write #tag in a note") } else { tr("Open a vault") },
            );
            return None;
        }
        let mut ask = None;
        crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            for (tag, count) in &self.tags {
                let depth = tag.matches('/').count();
                let label = format!("#{}", tag.rsplit('/').next().unwrap_or(tag));
                let resp =
                    row(ui, look, EXPLORER, &["note"], 14.0 * depth.min(8) as f32, &label, &count.to_string(), None);
                if !pyrite_engine::cmd::plugins::in_menu(s, pyrite_engine::extend::Menu::Tag).is_empty() {
                    crate::menu::show(egui::Popup::context_menu(&resp), |ui| {
                        crate::menu::title(ui, look, "hash", tag);
                        ask =
                            crate::menu::extensions(ui, look, s, pyrite_engine::extend::Menu::Tag, tag).or(ask.take());
                    });
                }
                if resp.on_hover_text(format!("#{tag}")).clicked() {
                    ask = Some(Ask::Run("workspace.showSearch", json!({"query": format!("tag:#{tag}")})));
                }
            }
        });
        ask
    }
}

/// The outline: the open note's headings, indented by level; the one the caret is under is
/// highlighted; a click goes there.
pub fn outline(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
    let hs = pyrite_engine::cmd::document::headings(&s.tab.doc);
    if hs.is_empty() {
        hint(ui, look, BACKLINKS, tr("No headings"));
        return None;
    }
    let caret = s.tab.sel.focus.block;
    let current = hs.iter().rposition(|(_, _, b)| *b <= caret);
    let top = hs.iter().map(|(l, _, _)| *l).min().unwrap_or(1);
    let mut ask = None;
    crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
        for (i, (level, text, block)) in hs.iter().enumerate() {
            let classes: &[&str] = if Some(i) == current { &["note", "is-active"] } else { &["note"] };
            let indent = 12.0 * f32::from(level.saturating_sub(top));
            if row(ui, look, BACKLINKS, classes, indent, text, "", None).clicked() {
                ask = Some(Ask::Caret(*block));
            }
        }
    });
    ask
}

/// The footnotes pane: the open note's footnotes, numbered as Reading view numbers them, each
/// with its text; a click goes to its definition.
pub fn footnotes(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
    let notes = pyrite_engine::cmd::document::footnotes(&s.tab.doc);
    if notes.is_empty() {
        hint(ui, look, BACKLINKS, tr("No footnotes"));
        return None;
    }
    let caret = s.tab.sel.focus.block;
    let mut ask = None;
    crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
        for n in &notes {
            let classes: &[&str] = if n.line == caret { &["note", "is-active"] } else { &["note"] };
            let text = if n.text.is_empty() { n.label.as_str() } else { n.text.as_str() };
            if row(ui, look, BACKLINKS, classes, 0.0, &format!("{}. {text}", n.number), "", None).clicked() {
                ask = Some(Ask::Caret(n.line));
            }
        }
    });
    ask
}

/// The properties pane: the open note's properties ([`crate::props`]), then every name the
/// vault uses (a click searches for it).
#[derive(Default)]
pub struct PropertiesPane {
    editing: crate::props::Editing,
}

impl PropertiesPane {
    /// Show it; what the person asks of the window comes back.
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        if s.tab_is_empty() || s.tab.graph_view.is_some() {
            hint(ui, look, BACKLINKS, tr("Open a note"));
            return None;
        }
        let props = s.properties_of(&s.tab.doc);
        if props.is_empty() {
            hint(ui, look, BACKLINKS, tr("No properties"));
        }
        let mut ask = None;
        crate::kinetic::show(ui, egui::ScrollArea::vertical().auto_shrink([false, false]), |ui| {
            let asked = self.editing.rows(ui, look, s, s.tab_id(), &props, &[BACKLINKS]);
            ask = asked.map(|(id, params)| Ask::Run(id, params));
            if s.graph.properties.is_empty() {
                return;
            }
            egui::CollapsingHeader::new(tr("All properties")).show(ui, |ui| {
                for (name, count) in &s.graph.properties {
                    if row(ui, look, BACKLINKS, &["note"], 0.0, name, &count.to_string(), None).clicked() {
                        ask = Some(Ask::Run("workspace.showSearch", json!({"query": format!("[{name}]")})));
                    }
                }
            });
        });
        ask
    }
}
