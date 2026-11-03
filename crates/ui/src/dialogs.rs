//! The window's dialogs: rename a note, confirm a deletion, open a vault (the picker), a note
//! changed outside Pyrite, Local History (File recovery) and Agent Control. Each is open while
//! its field of [`App`] is set and runs commands; none holds document logic.

use egui::{Align2, Key, Modifiers};
use serde_json::{Value, json};

use crate::App;

/// The Rename dialog: what is renamed (vault path), its folder (`dir/`), its name without
/// its extension, the extension kept (`.md`), and the name being typed.
pub(crate) struct Rename {
    pub(crate) from: String,
    pub(crate) folder: String,
    pub(crate) name: String,
    pub(crate) ext: String,
    pub(crate) new_name: String,
    pub(crate) focused: bool,
    pub(crate) error: Option<String>,
}
impl Rename {
    pub(crate) fn new(from: &str) -> Rename {
        let (folder, file) = match from.rsplit_once('/') {
            Some((dir, file)) => (format!("{dir}/"), file),
            None => (String::new(), from),
        };
        let (name, ext) = match file.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() && matches!(ext, "md" | "canvas") => (stem, format!(".{ext}")),
            _ => (file, String::new()),
        };
        Rename {
            from: from.to_string(),
            folder,
            name: name.to_string(),
            ext,
            new_name: name.to_string(),
            focused: false,
            error: None,
        }
    }
}
/// The Local History window's state: the note, its snapshots (id, time, size), the one
/// chosen and its text.
pub(crate) struct History {
    pub(crate) path: String,
    pub(crate) snapshots: Vec<(u64, String, u64)>,
    pub(crate) selected: Option<u64>,
    pub(crate) preview: Option<(u64, String)>,
}
impl History {
    pub(crate) fn new(r: &Value) -> History {
        let snapshots: Vec<(u64, String, u64)> = r
            .get("snapshots")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|s| {
                Some((s.get("id")?.as_u64()?, s.get("time")?.as_str()?.to_string(), s.get("size")?.as_u64()?))
            })
            .collect();
        History {
            path: r.get("path").and_then(Value::as_str).unwrap_or_default().to_string(),
            selected: snapshots.first().map(|s| s.0),
            snapshots,
            preview: None,
        }
    }
}
/// The dialog whose default button was given the focus when it opened (once: Tab may move
/// it after). Pyrite can be used with the keyboard alone (owner's rule, 2026-11-03).
#[derive(Default)]
pub(crate) struct DialogFocus(Option<&'static str>);

impl DialogFocus {
    /// `button` is `dialog`'s default: it gets the focus the first frame the dialog shows.
    pub(crate) fn default_button(&mut self, dialog: &'static str, button: &egui::Response) {
        if self.0 != Some(dialog) {
            self.0 = Some(dialog);
            button.request_focus();
        }
    }

    /// `dialog` closed: it gives its default the focus again next time.
    pub(crate) fn closed(&mut self, dialog: &'static str) {
        if self.0 == Some(dialog) {
            self.0 = None;
        }
    }
}

impl App {
    /// The open note changed on disk while it had unsaved edits: which version to keep.
    pub(crate) fn conflict(&mut self, ctx: &egui::Context) {
        let Some(path) = self.session.disk.conflict.clone() else { return };
        let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("This note").to_string();
        let mut keep = None;
        egui::Window::new("Note changed outside Pyrite")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                ui.label(format!("“{name}” was changed by another program while you were editing it here."));
                ui.label("Which version do you want to keep?");
                ui.horizontal(|ui| {
                    // The safe choice has the focus: Enter takes it, Tab goes to the others.
                    let both = ui.button("Keep both").on_hover_text("Yours goes to a new note named “(conflict …)”");
                    self.dialog_focus.default_button("conflict", &both);
                    if both.clicked() {
                        keep = Some("both");
                    }
                    if ui.button("Keep mine").on_hover_text("Write your version over the other one").clicked() {
                        keep = Some("mine");
                    }
                    if ui.button("Keep the other").on_hover_text("Your unsaved edits are dropped").clicked() {
                        keep = Some("disk");
                    }
                });
            });
        if let Some(keep) = keep {
            self.dialog_focus.closed("conflict");
            self.run("file.resolveConflict", json!({"keep": keep}));
            self.last_edit = None;
        }
    }

    /// The Agent Control window: the channel agents reach this window on, and their last
    /// requests (`tools.agentControl`, read again each frame while it shows).
    /// Rename a note or folder: its name now (greyed), and the new name, selected whole so
    /// typing replaces it.
    pub(crate) fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.rename.take() else { return };
        let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut go = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        egui::Window::new("Rename").collapsible(false).resizable(false).anchor(Align2::CENTER_TOP, [0.0, 80.0]).show(
            ctx,
            |ui| {
                egui::Grid::new("rename").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label("Current name");
                    let mut current = r.name.clone();
                    ui.add_enabled(false, egui::TextEdit::singleline(&mut current).desired_width(300.0));
                    ui.end_row();
                    ui.label("New name");
                    let out = egui::TextEdit::singleline(&mut r.new_name).desired_width(300.0).show(ui);
                    // A character a name can't hold never enters the field.
                    if out.response.changed()
                        && let Some(c) = pyrite_engine::model::forbidden_name_char(&r.new_name)
                    {
                        r.new_name
                            .retain(|c| !pyrite_engine::model::FORBIDDEN_NAME_CHARS.contains(&c) && !c.is_control());
                        r.error = Some(format!("A name can't contain {c} (nor / \\ : * ? \" < > |)."));
                    }
                    if !r.focused {
                        r.focused = true;
                        out.response.request_focus();
                        let mut state = out.state;
                        let end = egui::text::CCursor::new(r.new_name.chars().count());
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
                        state.store(ui.ctx(), out.response.id);
                    }
                    ui.end_row();
                });
                if let Some(e) = &r.error {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                ui.horizontal(|ui| {
                    if ui.button("Rename").clicked() {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            },
        );
        if go {
            let name = r.new_name.trim();
            if name.is_empty() {
                r.error = Some("A name can't be empty.".into());
            } else if name == r.name {
                close = true;
            } else {
                let to = format!("{}{name}{}", r.folder, r.ext);
                match self.session.run("file.rename", &json!({"from": r.from, "to": to})) {
                    Ok(_) => close = true,
                    Err(e) => r.error = Some(e.to_string()),
                }
            }
        }
        if !close {
            self.rename = Some(r);
        }
    }

    /// A note's snapshots: pick one on the left, read it on the right, put it back.
    pub(crate) fn local_history(&mut self, ctx: &egui::Context) {
        let Some(mut h) = self.history.take() else { return };
        let mut open = !ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if h.preview.as_ref().map(|(id, _)| *id) != h.selected {
            h.preview = h.selected.map(|id| {
                let text = self
                    .session
                    .run("recovery.show", &json!({"id": id, "path": h.path}))
                    .ok()
                    .and_then(|r| r.get("text").and_then(Value::as_str).map(String::from))
                    .unwrap_or_default();
                (id, text)
            });
        }
        let mut restore = None;
        let name = std::path::Path::new(&h.path).file_stem().and_then(|n| n.to_str()).unwrap_or("").to_string();
        egui::Window::new(format!("Local history · {name}"))
            .open(&mut open)
            .collapsible(false)
            .default_size([680.0, 420.0])
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                if h.snapshots.is_empty() {
                    ui.label("No snapshot of this note yet: one is taken when it is saved.");
                    return;
                }
                ui.horizontal_top(|ui| {
                    egui::ScrollArea::vertical().id_salt("snapshots").max_width(190.0).show(ui, |ui| {
                        for (id, time, size) in &h.snapshots {
                            let label = format!("{time}  ·  {size} B");
                            if ui.selectable_label(h.selected == Some(*id), label).clicked() {
                                h.selected = Some(*id);
                            }
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        egui::ScrollArea::vertical().id_salt("snapshot-text").max_height(340.0).show(ui, |ui| {
                            let text = h.preview.as_ref().map_or("", |(_, t)| t.as_str());
                            ui.add(egui::Label::new(egui::RichText::new(text).monospace()).wrap());
                        });
                        ui.separator();
                        if ui.button("Restore this version").on_hover_text("Undo takes it back").clicked() {
                            restore = h.selected;
                        }
                    });
                });
            });
        if let Some(id) = restore {
            let path = h.path.clone();
            let here = self.session.tab.path.as_ref().is_some_and(|p| p.to_string_lossy() == path);
            if !here {
                self.run("file.open", json!({"path": path}));
            }
            self.run("recovery.restore", json!({"id": id}));
            self.editor.reveal = true;
            open = false;
        }
        if open {
            self.history = Some(h);
        }
    }

    pub(crate) fn agent_control(&mut self, ctx: &egui::Context) {
        if !self.agent_window {
            return;
        }
        let info = self.session.run("tools.agentControl", &json!({})).unwrap_or_default();
        let at = |k: &str| info.get(k).cloned().unwrap_or(Value::Null);
        let mut open = !ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut clear = false;
        egui::Window::new("Agent control")
            .open(&mut open)
            .collapsible(false)
            .default_width(460.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                match at("channel").as_object() {
                    Some(c) => {
                        let kind = c.get("kind").and_then(Value::as_str).unwrap_or("");
                        let port = c
                            .get("port")
                            .and_then(Value::as_u64)
                            .map(|p| format!(" on 127.0.0.1:{p}"))
                            .unwrap_or_default();
                        ui.label(format!("Listening: {kind}{port}"));
                        if let Some(k) = c.get("keyFile").and_then(Value::as_str) {
                            ui.label(egui::RichText::new(format!("Key file: {k}")).small().weak());
                        }
                    }
                    None => {
                        ui.label("No agent channel is open in this window.");
                        ui.label(
                            egui::RichText::new(
                                "Start the app with --control PORT, or use `pyrite-cli mcp` / `serve`.",
                            )
                            .small()
                            .weak(),
                        );
                    }
                }
                ui.label(format!(
                    "{} requests, {} failed · {} commands available · edits signed “{}”",
                    at("count"),
                    at("failed"),
                    at("commands"),
                    at("author").as_str().unwrap_or("")
                ));
                ui.separator();
                let recent = at("recent").as_array().cloned().unwrap_or_default();
                if recent.is_empty() {
                    ui.label(egui::RichText::new("No request yet").weak());
                }
                egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                    for r in recent.iter().rev() {
                        let ok = r.get("ok").and_then(Value::as_bool) == Some(true);
                        let when = r
                            .get("at")
                            .and_then(Value::as_i64)
                            .map(|t| {
                                pyrite_engine::clock::format("HH:mm:ss", &pyrite_engine::clock::DateTime::from_unix(t))
                            })
                            .unwrap_or_default();
                        let cmd = r.get("command").and_then(Value::as_str).unwrap_or("");
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(when).monospace().weak());
                            ui.label(if ok { "✓" } else { "✗" });
                            ui.label(egui::RichText::new(cmd).monospace());
                            if let Some(e) = r.get("error").and_then(Value::as_str) {
                                ui.label(egui::RichText::new(e).small().color(ui.visuals().error_fg_color));
                            }
                        });
                    }
                });
                if ui.button("Clear").clicked() {
                    clear = true;
                }
            });
        if clear {
            let _ = self.session.run("tools.agentControl", &json!({"clear": true}));
        }
        if !open {
            self.agent_window = false;
        }
    }

    /// Show the vault picker at `path` (default: the vault, else the home folder).
    pub(crate) fn browse(&mut self, path: Option<String>) {
        let params = path.map_or_else(|| json!({}), |p| json!({"path": p}));
        self.picker = Some(self.session.run("vault.browse", &params).map_err(|e| e.to_string()));
        self.recent = self
            .session
            .run("vault.recent", &json!({}))
            .ok()
            .and_then(|r| r.get("vaults").and_then(Value::as_array).cloned())
            .unwrap_or_default();
    }

    /// Confirm before a note goes to the vault's trash.
    pub(crate) fn confirm_delete(&mut self, ctx: &egui::Context) {
        let Some(path) = self.confirm_delete.clone() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        egui::Window::new("Delete note")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                // A note's name, without `.md` (implicit everywhere).
                ui.label(format!("Delete “{}”?", path.strip_suffix(".md").unwrap_or(&path)));
                ui.label("It goes to the vault's .trash folder, where it can be recovered.");
                ui.horizontal(|ui| {
                    // Delete has the focus: Enter confirms, Tab goes to Cancel, Escape cancels.
                    let delete = ui.button("Delete");
                    self.dialog_focus.default_button("delete", &delete);
                    if delete.clicked() {
                        let _ = self.session.run("file.delete", &json!({"path": path}));
                        done = true;
                    }
                    if ui.button("Cancel").clicked() {
                        done = true;
                    }
                });
            });
        if done {
            self.dialog_focus.closed("delete");
            self.confirm_delete = None;
        }
    }

    /// Choose a folder and open it as the vault.
    pub(crate) fn picker(&mut self, ctx: &egui::Context) {
        let Some(state) = self.picker.clone() else { return };
        let mut close = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut go: Option<String> = None;
        let mut open: Option<String> = None;
        let mut forget: Option<String> = None;
        let mut system = false;
        let recent = self.recent.clone();
        egui::Window::new("Open a vault")
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                if !recent.is_empty() {
                    ui.strong("Recent vaults");
                    for v in &recent {
                        let (Some(path), name) = (v["path"].as_str(), v["name"].as_str().unwrap_or("")) else {
                            continue;
                        };
                        ui.horizontal(|ui| {
                            let exists = v["exists"].as_bool() == Some(true);
                            let label = if v["open"].as_bool() == Some(true) {
                                format!("{name}   (open)")
                            } else {
                                name.to_string()
                            };
                            if ui.add_enabled(exists, egui::Button::new(label)).on_hover_text(path).clicked() {
                                open = Some(path.to_string());
                            }
                            ui.label(egui::RichText::new(path).small().weak());
                            if ui.small_button("Remove from list").clicked() {
                                forget = Some(path.to_string());
                            }
                        });
                    }
                    ui.separator();
                }
                if self.pick_folder.is_some() {
                    if ui
                        .button("Open folder as vault…")
                        .on_hover_text("Choose the folder in the system's dialog")
                        .clicked()
                    {
                        system = true;
                    }
                    ui.separator();
                }
                match &state {
                    Err(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                        if ui.button("Home folder").clicked() {
                            go = Some(String::new());
                        }
                    }
                    Ok(v) => {
                        let here = v["path"].as_str().unwrap_or("").to_string();
                        ui.label(egui::RichText::new(&here).monospace());
                        ui.horizontal(|ui| {
                            if let Some(parent) = v["parent"].as_str()
                                && ui.button("Up").clicked()
                            {
                                go = Some(parent.to_string());
                            }
                            if ui.button("Open this folder").clicked() {
                                open = Some(here.clone());
                            }
                        });
                        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                            for f in v["folders"].as_array().into_iter().flatten() {
                                let name = f["name"].as_str().unwrap_or("");
                                let label = if f["isVault"].as_bool() == Some(true) {
                                    format!("{name}   (vault)")
                                } else {
                                    name.to_string()
                                };
                                if ui.button(label).clicked()
                                    && let Some(p) = f["path"].as_str()
                                {
                                    go = Some(p.to_string());
                                }
                            }
                        });
                    }
                }
            });
        if system && let Some(dialog) = self.pick_folder {
            let start = state.as_ref().ok().and_then(|v| v["path"].as_str()).map(std::path::PathBuf::from);
            // Cancelled: the picker stays.
            open = dialog(start.as_deref()).map(|p| p.display().to_string()).or(open);
        }
        if let Some(p) = forget {
            let _ = self.session.run("vault.forget", &json!({"path": p}));
            let here =
                self.picker.as_ref().and_then(|r| r.as_ref().ok()).and_then(|v| v["path"].as_str().map(String::from));
            self.browse(here);
            return;
        }
        if let Some(p) = go {
            self.browse(if p.is_empty() { None } else { Some(p) });
            return;
        }
        if let Some(p) = open {
            let _ = self.session.run("vault.open", &json!({"path": p}));
            close = true;
        }
        if close {
            self.picker = None;
        }
    }
}
