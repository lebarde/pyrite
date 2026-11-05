//! The side panels' other views: search (left), tags (left), outline (right) and properties
//! (right), and the row of buttons that switches a panel's view (`workspace.show*`). Thin:
//! each view reads a command's answer or the session's note and asks for commands; colours
//! and spacing come from the theme's `sidebar` nodes (and `mark` for search hits).

use egui::epaint::text::TextWrapping;
use egui::{Sense, vec2};
use pyrite_engine::style::{Node, State};
use pyrite_engine::{LeftView, RightView, Session};
use pyrite_i18n::tr;
use serde_json::{Value, json};

use crate::look::{Look, color, paint_box, tint};
use crate::shell::{Ask, BACKLINKS, EXPLORER, row};

/// The view buttons of a panel: (command, icon, active).
pub fn switcher(
    ui: &mut egui::Ui,
    look: &mut Look,
    s: &Session,
    panel: Node<'static>,
    views: &[(&'static str, bool)],
) -> Option<Ask> {
    let mut ask = None;
    ui.horizontal(|ui| {
        for &(id, on) in views {
            let Some(spec) = s.registry().get(id) else { continue };
            if icon_button(ui, look, panel, spec.icon, tr(spec.label), s.shortcut(spec), Some(on)).clicked() && !on {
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
    let side = 26.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side), Sense::click());
    let state = if resp.hovered() { State::HOVER } else { 0 };
    let classes: &[&str] = if on == Some(true) { &["is-active"] } else { &[] };
    let style = look.style(&[panel, Node::with("button", classes).state(state)]);
    paint_box(ui.painter(), rect, &style);
    crate::icons::paint(icon, ui.painter(), rect.shrink(5.0), tint(style.color, &style));
    resp.widget_info(|| match on {
        Some(on) => egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, label),
        None => egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label),
    });
    let tip = if key.is_empty() { label.to_string() } else { format!("{label} ({})", crate::bars::key_label(key)) };
    resp.on_hover_text(tip)
}

/// A panel's search field, drawn from the theme's `sidebar input` (`:focus` while typing in
/// it): its box, a magnifier in its left padding, the text in its font.
pub fn search_field(ui: &mut egui::Ui, look: &mut Look, text: &mut String, hint: &str) -> egui::Response {
    let id = ui.make_persistent_id("panel-search");
    let focused = ui.memory(|m| m.has_focus(id));
    let st = look.style(&[EXPLORER, Node::new("input").state(if focused { State::FOCUS } else { 0 })]);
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
    let edit = egui::TextEdit::singleline(text)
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
    switcher(
        ui,
        look,
        s,
        EXPLORER,
        &[
            ("workspace.showFiles", v == LeftView::Files),
            ("workspace.showSearch", v == LeftView::Search),
            ("workspace.showTags", v == LeftView::Tags),
            ("workspace.showBookmarks", v == LeftView::Bookmarks),
        ],
    )
}

/// The right panel's buttons.
pub fn right_switcher(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
    let v = s.workspace.right_view;
    switcher(
        ui,
        look,
        s,
        BACKLINKS,
        &[
            ("workspace.showBacklinks", v == RightView::Backlinks),
            ("workspace.showOutline", v == RightView::Outline),
            ("workspace.showProperties", v == RightView::Properties),
            ("workspace.showOutgoing", v == RightView::Outgoing),
        ],
    )
}

/// A field of a command's answer (null when missing).
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn hint(ui: &mut egui::Ui, look: &mut Look, panel: Node<'static>, text: &str) {
    let faint = look.style(&[panel, Node::with("span", &["hint"])]);
    ui.label(egui::RichText::new(tr(text)).color(color(faint.color)).font(look.font(&faint)));
}

/// The search pane: a query field (`search.global`'s language), then each matching note and
/// its lines, the hits highlighted. Searched again when the query, the vault or the open note
/// changes, once typing pauses for [`SEARCH_PAUSE`] (a search reads the whole vault: 90 ms
/// on 20,000 notes, too much for every keystroke).
/// Seconds without a change before the search pane searches again.
pub const SEARCH_PAUSE: f64 = 0.25;

/// What search results depend on: the query, the vault's files and index, the open note.
type SearchKey = (String, u64, u64, usize, bool);

#[derive(Default)]
pub struct SearchPane {
    query: String,
    /// What the results were computed for.
    key: Option<SearchKey>,
    /// A change not searched yet, and when it was first seen.
    waiting: Option<(SearchKey, f64)>,
    results: Vec<Value>,
    error: Option<String>,
    /// The session's query last seen (`workspace.showSearch {"query"}` sets it).
    seen: String,
    focus: bool,
    /// The replace row is open, with what replaces the query's hits.
    replacing: bool,
    replacement: String,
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
            let edit = egui::TextEdit::singleline(&mut self.replacement).frame(egui::Frame::NONE);
            ui.add(edit.hint_text(tr("Replace with")).font(look.font(&field)).desired_width(f32::INFINITY));
        });
        // (With nothing to put instead, a stray Enter in the dialog would delete every match:
        // agents can ask for that, the window doesn't offer it.)
        let can = !self.replacement.is_empty();
        let replace = ui.add_enabled(can, egui::Button::new(tr("Replace all"))).clicked();
        replace.then(|| Ask::Replace(self.query.clone(), self.replacement.clone()))
    }

    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> Option<Ask> {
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
        let key = (self.query.clone(), s.files_version, s.graph.version(), s.tab.doc.blocks.len(), s.tab.dirty);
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
            self.results = if self.query.trim().is_empty() {
                Vec::new()
            } else {
                match s.run("search.global", &json!({"query": self.query})) {
                    Ok(r) => at(&r, "results").as_array().cloned().unwrap_or_default(),
                    Err(e) => {
                        self.error = Some(e.to_string());
                        Vec::new()
                    }
                }
            };
            // A failed search is no news for the status bar.
            if self.error.is_some() {
                s.status.clear();
            }
        }
        if self.query.trim().is_empty() {
            return None;
        }
        if self.results.is_empty() {
            hint(ui, look, EXPLORER, if self.error.is_some() { "Type a word to look for" } else { "No matches" });
            return None;
        }
        let lines: usize = self.results.iter().map(|r| at(r, "matches").as_array().map_or(0, Vec::len)).sum();
        ui.horizontal(|ui| {
            hint(ui, look, EXPLORER, &format!("{} notes · {lines} lines", self.results.len()));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = tr("Replace in Vault");
                if icon_button(ui, look, EXPLORER, "replace", label, "", Some(self.replacing)).clicked() {
                    self.replacing = !self.replacing;
                }
            });
        });
        let mut ask = self.replace_row(ui, look);
        let mark = look.style(&[crate::editor::EDITOR, Node::new("p"), Node::new("mark")]);
        let item = look.style(&[EXPLORER, Node::new("item")]);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for r in &self.results {
                let path = at(r, "path").as_str().unwrap_or("").to_string();
                let name = at(r, "name").as_str().unwrap_or("");
                let matches = at(r, "matches").as_array().cloned().unwrap_or_default();
                let count = if matches.is_empty() { String::new() } else { matches.len().to_string() };
                let resp = row(ui, look, EXPLORER, &["note"], 0.0, name, &count, None);
                if resp.middle_clicked() || resp.clicked() && ui.input(|i| i.modifiers.command) {
                    ask = Some(Ask::OpenInNewTab(path.clone()));
                } else if resp.clicked() {
                    ask = Some(Ask::Open(path.clone()));
                }
                for m in matches.iter().take(8) {
                    let text = at(m, "text").as_str().unwrap_or("");
                    let block = at(m, "block").as_u64().unwrap_or(0) as usize;
                    let ranges: Vec<(usize, usize)> = at(m, "ranges")
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|r| Some((r.get(0)?.as_u64()? as usize, r.get(1)?.as_u64()? as usize)))
                        .collect();
                    if snippet_row(ui, look, &item, &mark, text, &ranges).clicked() {
                        ask = Some(Ask::Find(path.clone(), block));
                    }
                }
                ui.add_space(4.0);
            }
        });
        ask
    }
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
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let h = galley.size().y + 6.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let state = if resp.hovered() { State::HOVER } else { 0 };
    let style = look.style(&[EXPLORER, Node::new("item").state(state)]);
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
                if s.vault_root.is_some() { "No tags yet: write #tag in a note" } else { "Open a vault" },
            );
            return None;
        }
        let mut ask = None;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (tag, count) in &self.tags {
                let depth = tag.matches('/').count();
                let label = format!("#{}", tag.rsplit('/').next().unwrap_or(tag));
                let resp =
                    row(ui, look, EXPLORER, &["note"], 14.0 * depth.min(8) as f32, &label, &count.to_string(), None);
                if resp.on_hover_text(format!("#{tag}")).clicked() {
                    ask = Some(Ask::Run("workspace.showSearch", json!({"query": format!("tag:#{tag}")})));
                }
            }
        });
        ask
    }
}

/// The bookmarks (`bookmark.list`): a click opens one (Mod+click: a note in a new tab); the
/// context menu moves one up or down, or removes it.
pub fn bookmarks(ui: &mut egui::Ui, look: &mut Look, s: &mut Session) -> Option<Ask> {
    if s.vault_root.is_none() {
        hint(ui, look, EXPLORER, "Open a vault");
        return None;
    }
    let items =
        s.run("bookmark.list", &json!({})).ok().and_then(|r| at(&r, "items").as_array().cloned()).unwrap_or_default();
    if items.is_empty() {
        hint(ui, look, EXPLORER, "No bookmarks yet: Bookmark in a note's menu or the palette");
        return None;
    }
    let mut ask = None;
    let last = items.len().saturating_sub(1);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        for (i, it) in items.iter().enumerate() {
            let kind = at(it, "type").as_str().unwrap_or("");
            let label = at(it, "label").as_str().unwrap_or("");
            let class = if kind == "folder" { "folder" } else { "note" };
            let hint_text = match kind {
                "search" => "search",
                "folder" => "folder",
                _ => at(it, "path").as_str().and_then(|p| p.rsplit_once('/')).map_or("", |(f, _)| f),
            };
            let resp = row(ui, look, EXPLORER, &[class], 0.0, label, hint_text, None);
            let new_tab = resp.middle_clicked() || resp.clicked() && ui.input(|x| x.modifiers.command);
            if new_tab || resp.clicked() {
                ask = Some(Ask::Run("bookmark.open", json!({"index": i, "newTab": new_tab})));
            }
            resp.context_menu(|ui| {
                crate::menu::title(ui, look, "bookmark", label);
                ui.separator();
                if i > 0 && crate::menu::item(ui, look, "undo", tr("Move up"), "", &[], true).clicked() {
                    ask = Some(Ask::Run("bookmark.move", json!({"from": i, "to": i - 1})));
                }
                if i < last && crate::menu::item(ui, look, "redo", tr("Move down"), "", &[], true).clicked() {
                    ask = Some(Ask::Run("bookmark.move", json!({"from": i, "to": i + 1})));
                }
                if crate::menu::command_with(ui, look, s, "bookmark.remove", Some(tr("Remove bookmark")), &["danger"]) {
                    ask = Some(Ask::Run("bookmark.remove", json!({"index": i})));
                }
                if ask.is_some() {
                    ui.close();
                }
            });
        }
    });
    ask
}

/// The outline: the open note's headings, indented by level; the one the caret is under is
/// highlighted; a click goes there.
pub fn outline(ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
    let hs = pyrite_engine::cmd::document::headings(&s.tab.doc);
    if hs.is_empty() {
        hint(ui, look, BACKLINKS, "No headings");
        return None;
    }
    let caret = s.tab.sel.focus.block;
    let current = hs.iter().rposition(|(_, _, b)| *b <= caret);
    let top = hs.iter().map(|(l, _, _)| *l).min().unwrap_or(1);
    let mut ask = None;
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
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

/// The properties pane: the open note's frontmatter, each value editable (Enter saves it with
/// `props.editProperty`), × removes one, and a row to add one.
#[derive(Default)]
pub struct PropertiesPane {
    /// The property being edited and its text.
    editing: Option<(String, String)>,
    /// A new property being typed: name and value.
    adding: Option<(String, String)>,
}

impl PropertiesPane {
    pub fn show(&mut self, ui: &mut egui::Ui, look: &mut Look, s: &Session) -> Option<Ask> {
        let mut ask = None;
        if s.tab_is_empty() || s.tab.graph_view.is_some() {
            hint(ui, look, BACKLINKS, "Open a note");
            return None;
        }
        let key_style = look.style(&[BACKLINKS, Node::with("item", &["folder"])]);
        if s.tab.doc.frontmatter.is_empty() && self.adding.is_none() {
            hint(ui, look, BACKLINKS, "No properties");
        }
        let width = ui.available_width();
        // Each property on its row: its name (a fixed column), its value, ×.
        let name_w = 76.0;
        let value_w = (width - name_w - 36.0).max(60.0);
        for (k, v) in &s.tab.doc.frontmatter {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(name_w, ui.spacing().interact_size.y), Sense::hover());
                ui.painter().text(
                    r.left_center(),
                    egui::Align2::LEFT_CENTER,
                    k,
                    look.font(&key_style),
                    color(key_style.color),
                );
                let mut text = match &self.editing {
                    Some((ek, t)) if ek == k => t.clone(),
                    _ => v.clone(),
                };
                let resp = ui.add(egui::TextEdit::singleline(&mut text).desired_width(value_w));
                if resp.changed() || resp.has_focus() {
                    self.editing = Some((k.clone(), text.clone()));
                }
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (resp.lost_focus() || enter && resp.has_focus())
                    && self.editing.as_ref().is_some_and(|(ek, _)| ek == k)
                {
                    if text != *v {
                        ask = Some(Ask::Run("props.editProperty", json!({"key": k, "value": text})));
                    }
                    self.editing = None;
                }
                if ui.small_button("×").on_hover_text(tr("Remove Property")).clicked() {
                    ask = Some(Ask::Run("props.removeProperty", json!({"key": k})));
                }
            });
        }
        if let Some((mut name, mut value)) = self.adding.take() {
            let mut keep = true;
            ui.horizontal(|ui| {
                let a = ui.add(egui::TextEdit::singleline(&mut name).hint_text(tr("name")).desired_width(name_w - 6.0));
                let b = ui.add(egui::TextEdit::singleline(&mut value).hint_text(tr("value")).desired_width(value_w));
                let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && (a.lost_focus() || b.lost_focus());
                if ui.small_button("✓").clicked() || enter {
                    if !name.trim().is_empty() {
                        ask = Some(Ask::Run("props.addProperty", json!({"key": name.trim(), "value": value})));
                    }
                    keep = false;
                }
            });
            if keep {
                self.adding = Some((name, value));
            }
        }
        if self.adding.is_none() && row(ui, look, BACKLINKS, &["action"], 0.0, tr("Add property"), "", None).clicked() {
            self.adding = Some((String::new(), String::new()));
        }
        ask
    }
}
