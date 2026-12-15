//! The window's dialogs: rename a note, confirm a deletion, open a vault (the picker), a note
//! changed outside Pyrite, Local History (File recovery) and Agent Control. Each is open while
//! its field of [`App`] is set and runs commands; none holds document logic.

use egui::{Align2, Key, Modifiers};
use pyrite_i18n::{fill, tr, trn};
use serde_json::{Value, json};

use crate::App;

/// A replace across the vault, counted, waiting for the user's yes.
#[derive(Clone)]
pub(crate) struct ReplacePlan {
    query: String,
    with: String,
    notes: u64,
    matches: u64,
    /// Lines the replace can't reach (`search.previewReplace`).
    unplaced: u64,
}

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
        let (dir, file) = pyrite_engine::model::split_folder(from);
        let folder = if dir.is_empty() { String::new() } else { format!("{dir}/") };
        // The extension is kept apart only for notes and boards: another file's is part of its name.
        let (name, ext) = match pyrite_engine::model::split_extension(file) {
            (stem, ext @ ("md" | "canvas")) => (stem, format!(".{ext}")),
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
/// A question a command's answer leaves to the window: the command did what it could without
/// asking (programmatic calls never open a dialog), and named what is left to decide. An agent
/// reads the same answer and decides for itself.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Question {
    /// A deleted note's own attachments (Delete File's `attachmentsLeft`, when Delete
    /// attachments with the note asks): delete them too?
    DeleteAttachments(Vec<String>),
    /// The links to what a rename or move took elsewhere (its `linksLeft`, when Automatically
    /// update internal links is off): rewrite them?
    UpdateLinks { links: u64, notes: u64 },
}

/// Closing something while programs run in its terminals, asked first (owner's decision,
/// 2026-12-12: Cancel or Close anyway; no question once the programs have ended).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Closing {
    /// The command that closes, run again once confirmed; none: the window closes.
    pub(crate) command: Option<(String, Value)>,
    /// How many terminals run a program there.
    pub(crate) running: usize,
    /// It is one tab, the terminal's own.
    pub(crate) one_tab: bool,
}

/// The commands that close every tab, ending their terminals: asked first, then run again.
pub(crate) const CLOSE_ALL: &[&str] = &["vault.open", "app.reload", "workspaces.load"];

/// The system's access to all files, on a phone (`App::files_access_granted`).
#[derive(Default)]
pub(crate) struct FilesAccess {
    /// What the system said, once told.
    pub(crate) granted: Option<bool>,
    /// The app's own folders: a vault in one needs no access.
    pub(crate) own: Vec<std::path::PathBuf>,
    /// The user asked for the system's setting.
    pub(crate) asked: bool,
    /// Not now: not asked again until the app starts again.
    pub(crate) dismissed: bool,
}

/// The most attachments named in the question; more are counted.
const MAX_NAMED: usize = 8;

impl Question {
    /// The question `answer` leaves, if any.
    pub(crate) fn of(answer: &Value) -> Option<Question> {
        if let Some(links) = answer.get("linksLeft") {
            let count = |key: &str| links.get(key).and_then(Value::as_u64).unwrap_or(0);
            let (links, notes) = (count("links"), count("notes"));
            return (links > 0).then_some(Question::UpdateLinks { links, notes });
        }
        let left: Vec<String> =
            answer.get("attachmentsLeft")?.as_array()?.iter().filter_map(|p| p.as_str().map(String::from)).collect();
        (!left.is_empty()).then_some(Question::DeleteAttachments(left))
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

/// The vault picker: the path typed, the folders that complete it.
pub(crate) struct Picker {
    pub(crate) input: String,
    /// `vault.completeFolder`'s answer, and the input it was asked for.
    answer: Option<(String, Value)>,
    /// The folder chosen in the list (Up, Down).
    selected: usize,
    focused: bool,
    /// Put the caret at the input's end (after a completion).
    caret_to_end: bool,
    error: Option<String>,
    /// Create new vault, asked from the picker: the picker waits under it.
    new_vault: Option<NewVault>,
}

/// Create new vault (#35, M35, as Obsidian's): its name, and where it goes.
#[derive(Default)]
struct NewVault {
    name: String,
    /// The place chosen among the app's ([`App::vault_places`]).
    place: usize,
    /// Where it goes when the app offers no places: the folder the picker was at.
    folder: Option<String>,
    focused: bool,
    error: Option<String>,
}

/// Where a phone keeps a new vault (the app says which folders: [`App::vault_places`]).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum VaultPlace {
    /// The device's shared storage (Documents): other apps see it, the app needs the access to
    /// all files.
    Device,
    /// The app's own folder: no access to ask, gone with the app.
    App,
}

impl VaultPlace {
    fn name(self) -> &'static str {
        match self {
            VaultPlace::Device => "Device storage",
            VaultPlace::App => "App storage",
        }
    }

    fn about(self) -> &'static str {
        match self {
            VaultPlace::Device => "Recommended: other apps see it too (a file manager, a sync app).",
            VaultPlace::App => "Seen by Pyrite alone, and deleted with it.",
        }
    }
}

impl Picker {
    /// The picker at `start` (its path, `~` for the home folder), else at the home folder.
    pub(crate) fn new(start: Option<&std::path::Path>) -> Picker {
        let home = pyrite_engine::io::home();
        let sep = std::path::MAIN_SEPARATOR;
        let input = match (start, home) {
            (Some(s), Some(h)) if s.starts_with(&h) => {
                let rest = s.strip_prefix(&h).map(|r| r.display().to_string()).unwrap_or_default();
                if rest.is_empty() { format!("~{sep}") } else { format!("~{sep}{rest}{sep}") }
            }
            (Some(s), _) => format!("{}{sep}", s.display()).replace(&format!("{sep}{sep}"), &sep.to_string()),
            (None, _) => format!("~{sep}"),
        };
        Picker { input, answer: None, selected: 0, focused: false, caret_to_end: true, error: None, new_vault: None }
    }

    /// What Enter opens: the folder chosen in the list when a name is being typed after the
    /// last separator, else the folder typed (when it exists).
    fn target(&self, answer: &Value, matches: &[Value]) -> Option<String> {
        let typing = answer["prefix"].as_str().is_some_and(|p| !p.is_empty());
        if typing {
            return matches.get(self.selected).and_then(|m| m["path"].as_str()).map(String::from);
        }
        (answer["dirExists"].as_bool() == Some(true))
            .then(|| answer.get("dir").and_then(Value::as_str).map(String::from))
            .flatten()
    }

    /// Complete the path with this folder, and go on typing after it.
    fn go_into(&mut self, m: &Value) {
        self.input = m["complete"].as_str().unwrap_or_default().to_string();
        self.caret_to_end = true;
    }
}

impl App {
    /// The open note changed on disk while it had unsaved edits: which version to keep.
    pub(crate) fn conflict(&mut self, ctx: &egui::Context) {
        let Some(path) = self.session.disk.conflict.clone() else { return };
        let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or(tr("This note")).to_string();
        let mut keep = None;
        egui::Window::new(tr("Note changed outside Pyrite"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    ui.label(fill(
                        tr("“{name}” was changed by another program while you were editing it here."),
                        &[("name", &name)],
                    ));
                    ui.label(tr("Which version do you want to keep?"));
                    ui.horizontal(|ui| {
                        // The safe choice has the focus: Enter takes it, Tab goes to the others.
                        let both = ui
                            .button(tr("Keep both"))
                            .on_hover_text(tr("Yours goes to a new note named “(conflict …)”"));
                        self.dialog_focus.default_button("conflict", &both);
                        if both.clicked() {
                            keep = Some("both");
                        }
                        if ui
                            .button(tr("Keep mine"))
                            .on_hover_text(tr("Write your version over the other one"))
                            .clicked()
                        {
                            keep = Some("mine");
                        }
                        if ui.button(tr("Keep the other")).on_hover_text(tr("Your unsaved edits are dropped")).clicked()
                        {
                            keep = Some("disk");
                        }
                    });
                })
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
        egui::Window::new(tr("Rename"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    egui::Grid::new("rename").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label(tr("Current name"));
                        let mut current = r.name.clone();
                        ui.add_enabled(
                            false,
                            crate::mirror::field(egui::TextEdit::singleline(&mut current)).desired_width(300.0),
                        );
                        ui.end_row();
                        ui.label(tr("New name"));
                        let out = crate::mirror::field(egui::TextEdit::singleline(&mut r.new_name))
                            .desired_width(300.0)
                            .show(ui);
                        // A character a name can't hold never enters the field.
                        if out.response.changed()
                            && let Some(c) = pyrite_engine::model::forbidden_name_char(&r.new_name)
                        {
                            r.new_name.retain(|c| {
                                !pyrite_engine::model::FORBIDDEN_NAME_CHARS.contains(&c) && !c.is_control()
                            });
                            r.error =
                                Some(fill(tr("A name can't contain {c} (nor / \\ : * ? \" < > |)."), &[("c", &c)]));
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
                        if ui.button(tr("Rename")).clicked() {
                            go = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            close = true;
                        }
                    });
                })
            });
        if go {
            let name = r.new_name.trim();
            if name.is_empty() {
                r.error = Some(tr("A name can't be empty.").into());
            } else if name == r.name {
                close = true;
            } else {
                let to = format!("{}{name}{}", r.folder, r.ext);
                match self.run_with("file.rename", json!({"from": r.from, "to": to})) {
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
        egui::Window::new(fill(tr("Local history · {name}"), &[("name", &name)]))
            .open(&mut open)
            .collapsible(false)
            .default_size([680.0, 420.0])
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    if h.snapshots.is_empty() {
                        ui.label(tr("No snapshot of this note yet: one is taken when it is saved."));
                        return;
                    }
                    ui.horizontal_top(|ui| {
                        crate::kinetic::show(
                            ui,
                            egui::ScrollArea::vertical().id_salt("snapshots").max_width(190.0),
                            |ui| {
                                for (id, time, size) in &h.snapshots {
                                    let label = format!("{time}  ·  {size} B");
                                    if ui.selectable_label(h.selected == Some(*id), label).clicked() {
                                        h.selected = Some(*id);
                                    }
                                }
                            },
                        );
                        ui.separator();
                        ui.with_layout(crate::mirror::column(), |ui| {
                            crate::kinetic::show(
                                ui,
                                egui::ScrollArea::vertical().id_salt("snapshot-text").max_height(340.0),
                                |ui| {
                                    let text = h.preview.as_ref().map_or("", |(_, t)| t.as_str());
                                    ui.add(egui::Label::new(egui::RichText::new(text).monospace()).wrap());
                                },
                            );
                            ui.separator();
                            if ui.button(tr("Restore this version")).on_hover_text(tr("Undo takes it back")).clicked() {
                                restore = h.selected;
                            }
                        });
                    });
                })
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
        egui::Window::new(tr("Agent control"))
            .open(&mut open)
            .collapsible(false)
            .default_width(460.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    match at("channel").as_object() {
                        Some(c) => {
                            let kind = c.get("kind").and_then(Value::as_str).unwrap_or("");
                            let port = c
                                .get("port")
                                .and_then(Value::as_u64)
                                .map(|p| fill(tr(" on 127.0.0.1:{port}"), &[("port", &p)]))
                                .unwrap_or_default();
                            ui.label(fill(tr("Listening: {kind}{port}"), &[("kind", &kind), ("port", &port)]));
                            if let Some(k) = c.get("keyFile").and_then(Value::as_str) {
                                ui.label(
                                    egui::RichText::new(fill(tr("Key file: {file}"), &[("file", &k)])).small().weak(),
                                );
                            }
                        }
                        None => {
                            ui.label(tr("No agent channel is open in this window."));
                            ui.label(
                                egui::RichText::new(tr(
                                    "Start the app with --control PORT, or use `pyrite-cli mcp` / `serve`.",
                                ))
                                .small()
                                .weak(),
                            );
                        }
                    }
                    ui.label(fill(
                    tr("{count} requests, {failed} failed · {commands} commands available · edits signed “{author}”"),
                    &[
                        ("count", &at("count")),
                        ("failed", &at("failed")),
                        ("commands", &at("commands")),
                        ("author", &at("author").as_str().unwrap_or("")),
                    ],
                ));
                    ui.separator();
                    let recent = at("recent").as_array().cloned().unwrap_or_default();
                    if recent.is_empty() {
                        ui.label(egui::RichText::new(tr("No request yet")).weak());
                    }
                    crate::kinetic::show(ui, egui::ScrollArea::vertical().max_height(280.0), |ui| {
                        for r in recent.iter().rev() {
                            let ok = r.get("ok").and_then(Value::as_bool) == Some(true);
                            let when = r
                                .get("at")
                                .and_then(Value::as_i64)
                                .map(|t| {
                                    pyrite_engine::clock::format(
                                        "HH:mm:ss",
                                        &pyrite_engine::clock::DateTime::from_unix(t),
                                    )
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
                    if ui.button(tr("Clear")).clicked() {
                        clear = true;
                    }
                })
            });
        if clear {
            let _ = self.session.run("tools.agentControl", &json!({"clear": true}));
        }
        if !open {
            self.agent_window = false;
        }
    }

    /// Show the vault picker at `path` (default: the folder holding the vault, else the home
    /// folder).
    pub(crate) fn browse(&mut self, path: Option<String>) {
        let start =
            path.map(std::path::PathBuf::from).or_else(|| self.session.vault_root.as_deref()?.parent().map(Into::into));
        self.picker = Some(Picker::new(start.as_deref()));
        self.recent = self
            .session
            .run("vault.recent", &json!({}))
            .ok()
            .and_then(|r| r.get("vaults").and_then(Value::as_array).cloned())
            .unwrap_or_default();
    }

    /// Confirm before files go where Deleted files says (the trash, or nowhere); "Don't ask
    /// again" turns Confirm file deletion off when they go.
    pub(crate) fn confirm_delete(&mut self, ctx: &egui::Context) {
        let Some((paths, params)) = self.confirm_delete.clone() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let title = if paths.len() > 1 { tr("Delete files") } else { tr("Delete file") };
        // A permanent delete (the command's `permanent`) says so whatever the setting.
        let permanent = params.get("permanent") == Some(&json!(true));
        egui::Window::new(title)
            .id(egui::Id::new("confirm-delete"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    match paths.as_slice() {
                        // A note's name, without `.md` (implicit everywhere).
                        [path] => {
                            ui.label(fill(
                                tr("Delete “{name}”?"),
                                &[("name", &path.strip_suffix(".md").unwrap_or(path))],
                            ));
                        }
                        _ => {
                            ui.label(fill(tr("Delete {n} files?"), &[("n", &paths.len().to_string())]));
                        }
                    }
                    ui.label(tr(if permanent {
                        "It is deleted for good: it can't be recovered."
                    } else {
                        where_deleted(&self.session)
                    }));
                    ui.checkbox(&mut self.delete_dont_ask, tr("Don't ask again"));
                    ui.horizontal(|ui| {
                        // Delete has the focus: Enter confirms, Tab goes to Cancel, Escape cancels.
                        let delete = ui.button(tr("Delete"));
                        self.dialog_focus.default_button("delete", &delete);
                        if delete.clicked() {
                            if self.delete_dont_ask {
                                self.run("files.setConfirmDelete", json!({"value": false}));
                            }
                            self.delete_confirmed = true;
                            self.run("file.delete", params.clone());
                            self.delete_confirmed = false;
                            done = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            done = true;
                        }
                    });
                })
            });
        if done {
            self.dialog_focus.closed("delete");
            self.confirm_delete = None;
        }
    }

    /// Confirm before the open note merges into another (Note composer's Confirm file merge).
    pub(crate) fn confirm_merge(&mut self, ctx: &egui::Context) {
        let Some(into) = self.confirm_merge.clone() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let from =
            self.session.tab.path.as_deref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned());
        let into_name =
            std::path::Path::new(&into).file_stem().map_or_else(|| into.clone(), |n| n.to_string_lossy().into_owned());
        egui::Window::new(tr("Merge notes"))
            .id(egui::Id::new("confirm-merge"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    let from = from.as_deref().unwrap_or("");
                    ui.label(fill(tr("Merge “{from}” into “{into}”?"), &[("from", &from), ("into", &into_name)]));
                    ui.label(fill(tr("“{from}” will be deleted."), &[("from", &from)]));
                    ui.horizontal(|ui| {
                        // Merge has the focus: Enter confirms, Escape cancels.
                        let merge = ui.button(tr("Merge"));
                        self.dialog_focus.default_button("merge", &merge);
                        if merge.clicked() {
                            self.merge_confirmed = true;
                            self.run("file.merge", json!({"path": into}));
                            self.merge_confirmed = false;
                            done = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            done = true;
                        }
                    });
                })
            });
        if done {
            self.dialog_focus.closed("merge");
            self.confirm_merge = None;
        }
    }

    /// Confirm before the open note is split by its headings (Split Note by Headings): the
    /// notes it will make, in its folder.
    pub(crate) fn confirm_split(&mut self, ctx: &egui::Context) {
        /// The most notes named; the others are counted.
        const SHOWN: usize = 12;
        let Some((params, notes)) = self.confirm_split.clone() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let from =
            self.session.tab.path.as_deref().and_then(|p| p.file_stem()).map(|n| n.to_string_lossy().into_owned());
        egui::Window::new(tr("Split note"))
            .id(egui::Id::new("confirm-split"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    let from = from.as_deref().unwrap_or("");
                    ui.label(fill(tr("Split “{from}” into these notes, in its folder?"), &[("from", &from)]));
                    for note in notes.iter().take(SHOWN) {
                        let name = std::path::Path::new(note)
                            .file_stem()
                            .map_or_else(|| note.clone(), |n| n.to_string_lossy().into_owned());
                        ui.label(format!("• {name}"));
                    }
                    if notes.len() > SHOWN {
                        ui.label(format!("• … (+{})", notes.len() - SHOWN));
                    }
                    ui.horizontal(|ui| {
                        // Split has the focus: Enter confirms, Escape cancels.
                        let split = ui.button(tr("Split"));
                        self.dialog_focus.default_button("split", &split);
                        if split.clicked() {
                            self.split_confirmed = true;
                            self.run("file.splitByHeadings", params.clone());
                            self.split_confirmed = false;
                            done = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            done = true;
                        }
                    });
                })
            });
        if done {
            self.dialog_focus.closed("split");
            self.confirm_split = None;
        }
    }

    /// Whether the window asks for the access to all files: the system said no, the open
    /// vault is elsewhere than the app's own folders, and the user didn't say not now.
    pub(crate) fn files_access_asking(&self) -> bool {
        let a = &self.files_access;
        a.granted == Some(false)
            && !a.dismissed
            && self.session.vault_root.as_ref().is_some_and(|root| !a.own.iter().any(|own| root.starts_with(own)))
    }

    /// Ask for the access to all files (a phone's, as Obsidian does for a vault in the
    /// device's storage): why, then Allow (the system's setting opens) or Not now.
    pub(crate) fn files_access_dialog(&mut self, ctx: &egui::Context) {
        if !self.files_access_asking() {
            return;
        }
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        egui::Window::new(tr("Access to your files"))
            .id(egui::Id::new("files-access"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    ui.label(tr(
                        "This vault is in your device's storage: Pyrite sees its folders, but not its notes until Android lets it reach all files.",
                    ));
                    ui.label(tr("In the setting that opens, turn on Allow access to manage all files, then come back."));
                    ui.horizontal(|ui| {
                        let allow = ui.button(tr("Allow…"));
                        self.dialog_focus.default_button("files-access", &allow);
                        if allow.clicked() {
                            self.files_access.asked = true;
                        }
                        if ui.button(tr("Not now")).clicked() {
                            done = true;
                        }
                    });
                })
            });
        if done {
            self.dialog_focus.closed("files-access");
            self.files_access.dismissed = true;
        }
    }

    /// Ask what a command's answer left to decide ([`Question`]).
    pub(crate) fn question(&mut self, ctx: &egui::Context) {
        let Some(question) = self.question.clone() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let paths = match question {
            Question::DeleteAttachments(paths) => paths,
            Question::UpdateLinks { links, notes } => {
                self.ask_update_links(ctx, links, notes, done);
                return;
            }
        };
        egui::Window::new(tr("Delete attachments"))
            .id(egui::Id::new("question"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    ui.label(tr("Also delete the attachments that only this note used?"));
                    for path in paths.iter().take(MAX_NAMED) {
                        ui.label(format!("• {path}"));
                    }
                    if paths.len() > MAX_NAMED {
                        let more = (paths.len() - MAX_NAMED).to_string();
                        ui.label(fill(tr("and {n} more"), &[("n", &more)]));
                    }
                    ui.label(tr(where_deleted(&self.session)));
                    ui.horizontal(|ui| {
                        let delete = ui.button(tr("Delete"));
                        self.dialog_focus.default_button("question", &delete);
                        if delete.clicked() {
                            self.run("file.delete", json!({"paths": paths}));
                            done = true;
                        }
                        if ui.button(tr("Keep")).clicked() {
                            done = true;
                        }
                    });
                })
            });
        if done {
            self.dialog_focus.closed("question");
            self.question = None;
        }
    }

    /// Ask whether the links a rename or move left follow it ([`Question::UpdateLinks`]):
    /// Update is focused; Escape (`escaped`) or Don't update forgets them.
    fn ask_update_links(&mut self, ctx: &egui::Context, links: u64, notes: u64, escaped: bool) {
        let mut answer = escaped.then_some(false);
        egui::Window::new(tr("Update links"))
            .id(egui::Id::new("question"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    let n = links.to_string();
                    let question =
                        trn("Update {n} link to the new place?", "Update {n} links to the new place?", links);
                    ui.label(fill(question, &[("n", &n)]));
                    let m = notes.to_string();
                    ui.label(fill(trn("In {n} note.", "In {n} notes.", notes), &[("n", &m)]));
                    ui.horizontal(|ui| {
                        let update = ui.button(tr("Update"));
                        self.dialog_focus.default_button("question", &update);
                        if update.clicked() {
                            answer = Some(true);
                        }
                        if ui.button(tr("Don't update")).clicked() {
                            answer = Some(false);
                        }
                    });
                })
            });
        if let Some(update) = answer {
            self.run("vault.updateMovedLinks", json!({"update": update}));
            self.dialog_focus.closed("question");
            self.question = None;
        }
    }

    /// What running `id` with `params` would close while programs run in terminals, to ask
    /// first; none when nothing runs there, or it was already confirmed.
    pub(crate) fn closing_ends_programs(&mut self, id: &str, params: &Value) -> Option<Closing> {
        if params.get("discard").and_then(Value::as_bool) == Some(true) || std::mem::take(&mut self.close_confirmed) {
            return None;
        }
        let tabs = self.session.tabs();
        let index = params.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok());
        let at = index.or_else(|| tabs.iter().position(|t| t.active));
        let ends = |t: &pyrite_engine::TabInfo| t.running && !t.pinned;
        let (running, one_tab) = match id {
            "workspace.closeTab" => (at.and_then(|i| tabs.get(i)).is_some_and(ends).into(), true),
            "workspace.closeOtherTabs" => {
                (tabs.iter().enumerate().filter(|(i, t)| Some(*i) != at && ends(t)).count(), false)
            }
            // Opening the vault already open closes nothing.
            "vault.open"
                if params
                    .get("path")
                    .and_then(Value::as_str)
                    .map(std::path::PathBuf::from)
                    .and_then(|p| p.canonicalize().ok())
                    == self.session.vault_root.clone() =>
            {
                (0, false)
            }
            _ if CLOSE_ALL.contains(&id) => (self.session.running_terminals(), false),
            _ => (0, false),
        };
        (running > 0).then(|| Closing { command: Some((id.to_string(), params.clone())), running, one_tab })
    }

    /// The window is closing while programs run in its terminals: it stays, and asks.
    pub(crate) fn ask_before_quitting(&mut self, ctx: &egui::Context) {
        if !ctx.input(|i| i.viewport().close_requested()) || std::mem::take(&mut self.quit_confirmed) {
            return;
        }
        let running = self.session.running_terminals();
        if running > 0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = Some(Closing { command: None, running, one_tab: false });
        }
    }

    /// Ask before closing what ends programs ([`Closing`]): Cancel has the focus, as Escape
    /// cancels; Close anyway runs the command again, or closes the window.
    pub(crate) fn confirm_close(&mut self, ctx: &egui::Context) {
        let Some(closing) = self.confirm_close.clone() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let mut confirmed = false;
        let text = if closing.one_tab {
            tr("A program is running in this terminal: closing the tab ends it.")
        } else if closing.running == 1 {
            tr("A program is running in a terminal: closing ends it.")
        } else {
            tr("Programs are running in several terminals: closing ends them.")
        };
        egui::Window::new(tr("Close"))
            .id(egui::Id::new("confirm-close"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    ui.label(text);
                    ui.horizontal(|ui| {
                        let cancel = ui.button(tr("Cancel"));
                        self.dialog_focus.default_button("confirm-close", &cancel);
                        done |= cancel.clicked();
                        confirmed = ui.button(tr("Close anyway")).clicked();
                    });
                })
            });
        if confirmed {
            match closing.command {
                Some((id, mut params)) if id.starts_with("workspace.close") => {
                    if let Some(p) = params.as_object_mut() {
                        p.insert("discard".into(), json!(true));
                    }
                    self.run(&id, params);
                }
                Some((id, params)) => {
                    self.close_confirmed = true;
                    self.run(&id, params);
                    self.close_confirmed = false;
                }
                None => {
                    self.quit_confirmed = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        if done || confirmed {
            self.dialog_focus.closed("confirm-close");
            self.confirm_close = None;
        }
    }

    /// Count what a replace across the vault would change, to ask before doing it.
    pub(crate) fn ask_replace(&mut self, query: String, with: String) {
        match self.session.run("search.previewReplace", &json!({"query": query})) {
            Ok(p) => {
                let count = |key: &str| p.get(key).and_then(serde_json::Value::as_u64).unwrap_or(0);
                let (notes, matches, unplaced) = (count("notes"), count("matches"), count("unplaced"));
                self.confirm_replace = Some(ReplacePlan { query, with, notes, matches, unplaced });
            }
            Err(e) => self.session.status = e.to_string(),
        }
    }

    /// Show what a replace across the vault changes, and ask.
    pub(crate) fn confirm_replace(&mut self, ctx: &egui::Context) {
        let Some(plan) = self.confirm_replace.clone() else { return };
        let mut done = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        egui::Window::new(tr("Replace in Vault"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, [0.0, 80.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    ui.label(fill(
                        tr("Replace “{query}” with “{with}”? Matches: {matches}, notes: {notes}."),
                        &[
                            ("query", &plan.query),
                            ("with", &plan.with),
                            ("matches", &plan.matches),
                            ("notes", &plan.notes),
                        ],
                    ));
                    ui.label(tr("Each note's former text stays in its File Recovery history."));
                    if plan.unplaced > 0 {
                        ui.label(fill(
                            tr("{lines} lines stay as they are: match case to reach them."),
                            &[("lines", &plan.unplaced)],
                        ));
                    }
                    ui.horizontal(|ui| {
                        let replace = ui.add_enabled(plan.matches > 0, egui::Button::new(tr("Replace all")));
                        self.dialog_focus.default_button("replace", &replace);
                        if replace.clicked() {
                            self.replace_all(&plan);
                            done = true;
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            done = true;
                        }
                    });
                })
            });
        if done {
            self.dialog_focus.closed("replace");
            self.confirm_replace = None;
        }
    }

    fn replace_all(&mut self, plan: &ReplacePlan) {
        let params = json!({"query": plan.query, "replace": plan.with});
        match self.run_with("search.replaceAll", params) {
            Ok(r) => {
                let count = |key: &str| r.get(key).and_then(serde_json::Value::as_u64).unwrap_or(0);
                let (matches, notes) = (count("matches"), count("notes"));
                let text = tr("Replaced. Matches: {matches}, notes: {notes}");
                self.session.status = fill(text, &[("matches", &matches), ("notes", &notes)]);
            }
            Err(e) => self.session.status = e.to_string(),
        }
    }

    /// Choose a folder and open it as the vault: type its path, with the folders that complete
    /// it listed under the field (`vault.completeFolder`). Up and Down choose one, Tab goes
    /// into it, Enter opens it as the vault (or the folder typed, when nothing follows its last
    /// separator), Escape closes; a click goes into a folder, a double click opens it. The
    /// vaults opened lately come first; the system's dialog is offered when there is one.
    pub(crate) fn picker(&mut self, ctx: &egui::Context) {
        let Some(mut p) = self.picker.take() else { return };
        if p.new_vault.is_some() {
            if self.new_vault_dialog(ctx, &mut p) {
                self.picker = Some(p);
            }
            return;
        }
        // The keys the picker uses, before the field sees them.
        let [close, enter, tab, up, down] = [Key::Escape, Key::Enter, Key::Tab, Key::ArrowUp, Key::ArrowDown]
            .map(|k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k)));
        let answer = self.picker_answer(&mut p);
        let matches: Vec<Value> = answer.get("matches").and_then(Value::as_array).cloned().unwrap_or_default();
        if down {
            p.selected = p.selected.saturating_add(1).min(matches.len().saturating_sub(1));
        }
        if up {
            p.selected = p.selected.saturating_sub(1);
        }
        let mut chosen = PickerChoice::default();
        if tab && let Some(m) = matches.get(p.selected) {
            p.go_into(m);
        }
        if enter {
            chosen.open = p.target(&answer, &matches);
            if chosen.open.is_none() {
                p.error = Some(tr("No such folder.").into());
            }
        }
        self.picker_dialog_answer(ctx, &mut chosen);
        let dialog = self.pick_folder.is_some().then_some(self.picking.is_some());
        // A phone's window is narrower than the dialog's wish: it takes the width it has.
        let room = (ctx.content_rect().width() - 2.0 * PICKER_MARGIN).max(0.0);
        egui::Window::new(tr("Open a vault"))
            .collapsible(false)
            .resizable(false)
            .default_width(520.0_f32.min(room))
            .max_width(room)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    recent_vaults(ui, &self.recent, self.compact, &mut chosen);
                    folder_field(ui, &mut p, &answer);
                    folder_list(ui, &mut p, &answer, &matches, up || down, &mut chosen);
                    ui.separator();
                    picker_buttons(ui, &p, &answer, &matches, dialog, &mut chosen);
                    ui.separator();
                    if ui.button(tr("Create new vault…")).clicked() {
                        chosen.create = true;
                    }
                })
            });
        if chosen.system
            && let Some(dialog) = self.pick_folder
        {
            let start = answer.get("dir").and_then(Value::as_str).map(std::path::PathBuf::from);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(dialog(start.as_deref()));
            });
            self.picking = Some(rx);
            ctx.request_repaint();
        }
        if chosen.create {
            // Without places of the app's, it goes in the folder the field names.
            let exists = answer.get("dirExists").and_then(Value::as_bool) == Some(true);
            let folder = answer.get("dir").and_then(Value::as_str).filter(|_| exists).map(String::from);
            p.new_vault = Some(NewVault { folder, ..Default::default() });
        }
        if let Some(path) = chosen.forget {
            self.run("vault.forget", json!({"path": path}));
            self.recent.retain(|v| v["path"].as_str() != Some(path.as_str()));
        }
        if let Some(path) = chosen.open {
            match self.run_with("vault.open", json!({"path": path})) {
                Ok(_) => return,
                Err(e) => p.error = Some(e.to_string()),
            }
        }
        if !close {
            self.picker = Some(p);
        }
    }

    /// Create new vault: its name, where it goes (the app's places, else the folder the picker
    /// was at), then Create (Enter) or Back (Escape, to the picker). Whether the picker stays.
    fn new_vault_dialog(&mut self, ctx: &egui::Context, p: &mut Picker) -> bool {
        let Some(mut form) = p.new_vault.take() else { return true };
        let [mut back, mut create] =
            [Key::Escape, Key::Enter].map(|k| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k)));
        let places = self.vault_places.clone();
        let parent = places.get(form.place).map(|(_, path)| path.display().to_string()).or_else(|| form.folder.clone());
        let name = form.name.trim().to_string();
        let ready = !name.is_empty() && parent.is_some();
        egui::Window::new(tr("Create new vault"))
            .id(egui::Id::new("new-vault"))
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(Align2::CENTER_TOP, [0.0, 60.0])
            .show(ctx, |ui| {
                crate::mirror::from_right(ui, crate::mirror::window(), |ui| {
                    ui.strong(tr("Vault name"));
                    let field = ui.add(
                        crate::mirror::field(egui::TextEdit::singleline(&mut form.name))
                            .hint_text(tr("My vault"))
                            .desired_width(f32::INFINITY),
                    );
                    if !std::mem::replace(&mut form.focused, true) {
                        field.request_focus();
                    }
                    if field.changed() {
                        form.error = None;
                    }
                    ui.add_space(6.0);
                    ui.strong(tr("Location"));
                    if places.is_empty() {
                        ui.monospace(parent.as_deref().unwrap_or(tr("No folder chosen")));
                        ui.label(
                            egui::RichText::new(tr("The folder named in the vault picker: Back to choose another."))
                                .small()
                                .weak(),
                        );
                    }
                    for (i, (place, path)) in places.iter().enumerate() {
                        if ui.radio_value(&mut form.place, i, tr(place.name())).changed() {
                            form.error = None;
                        }
                        ui.indent(("new-vault-place", i), |ui| {
                            ui.label(egui::RichText::new(tr(place.about())).small().weak());
                            ui.label(egui::RichText::new(path.display().to_string()).small().weak().monospace());
                        });
                    }
                    if let (Some(parent), false) = (&parent, name.is_empty()) {
                        let made = std::path::Path::new(parent).join(&name);
                        ui.add_space(6.0);
                        ui.label(fill(tr("Pyrite creates the folder {path}."), &[("path", &made.display())]));
                    }
                    if let Some(e) = &form.error {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.add_enabled(ready, egui::Button::new(tr("Create"))).clicked() {
                            create = true;
                        }
                        if ui.button(tr("Back")).clicked() {
                            back = true;
                        }
                    });
                })
            });
        if back {
            return true;
        }
        if create && let (Some(parent), true) = (parent, ready) {
            let needs_access = places.get(form.place).is_some_and(|(place, _)| *place == VaultPlace::Device)
                && self.files_access.granted == Some(false);
            if needs_access {
                self.files_access.asked = true;
                form.error = Some(
                    tr("Android must first let Pyrite reach all files: turn it on in the setting that opens, then come back and create the vault.")
                        .into(),
                );
            } else {
                match self.run_with("vault.create", json!({"name": name, "parent": parent})) {
                    Ok(_) => return false,
                    Err(e) => form.error = Some(e.to_string()),
                }
            }
        }
        p.new_vault = Some(form);
        true
    }

    /// `vault.completeFolder`'s answer for what is typed, asked again when that changed.
    fn picker_answer(&mut self, p: &mut Picker) -> Value {
        if p.answer.as_ref().is_none_or(|(asked, _)| *asked != p.input) {
            let answer = self
                .session
                .run("vault.completeFolder", &json!({"input": p.input}))
                .unwrap_or_else(|e| json!({"error": e.to_string()}));
            p.answer = Some((p.input.clone(), answer));
            p.selected = 0;
        }
        p.answer.as_ref().map(|(_, a)| a.clone()).unwrap_or_default()
    }

    /// The system's dialog, if it answered: its folder is the one to open.
    fn picker_dialog_answer(&mut self, ctx: &egui::Context, chosen: &mut PickerChoice) {
        let Some(rx) = &self.picking else { return };
        match rx.try_recv() {
            Ok(folder) => {
                self.picking = None;
                chosen.open = folder.map(|d| d.display().to_string()).or(chosen.open.take());
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100))
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.picking = None,
        }
    }
}

/// What the picker was asked for in this frame.
#[derive(Default)]
struct PickerChoice {
    /// The vault to open.
    open: Option<String>,
    /// The vault to take off the recent list.
    forget: Option<String>,
    /// Open the system's dialog.
    system: bool,
    /// Create new vault.
    create: bool,
}

/// The space the vault picker keeps from the window's edges.
const PICKER_MARGIN: f32 = 8.0;

/// The vaults opened lately, when there are any. On a narrow window (`compact`) each vault is
/// three lines stacked, so that none pushes another out of the dialog; on a wide one, a row:
/// the name, the path (elided at its end, whole on hover) and Remove.
fn recent_vaults(ui: &mut egui::Ui, recent: &[Value], compact: bool, chosen: &mut PickerChoice) {
    if recent.is_empty() {
        return;
    }
    ui.strong(tr("Recent vaults"));
    for v in recent {
        let (Some(path), name) = (v["path"].as_str(), v["name"].as_str().unwrap_or("")) else {
            continue;
        };
        let exists = v["exists"].as_bool() == Some(true);
        let label = if v["open"].as_bool() == Some(true) {
            fill(tr("{name}   (open)"), &[("name", &name)])
        } else {
            name.to_string()
        };
        if compact {
            // One widget a line, each as wide as the dialog: the path is elided at the end.
            if ui.add_enabled(exists, egui::Button::new(label).truncate()).on_hover_text(path).clicked() {
                chosen.open = Some(path.to_string());
            }
            ui.add(egui::Label::new(egui::RichText::new(path).small().weak()).truncate()).on_hover_text(path);
            if ui.small_button(tr("Remove from list")).clicked() {
                chosen.forget = Some(path.to_string());
            }
        } else {
            ui.horizontal(|ui| {
                if ui.add_enabled(exists, egui::Button::new(label)).on_hover_text(path).clicked() {
                    chosen.open = Some(path.to_string());
                }
                ui.add(egui::Label::new(egui::RichText::new(path).small().weak()).truncate()).on_hover_text(path);
                if ui.small_button(tr("Remove from list")).clicked() {
                    chosen.forget = Some(path.to_string());
                }
            });
        }
    }
    ui.separator();
}

/// The path typed, with what the keys do and what is wrong with it.
fn folder_field(ui: &mut egui::Ui, p: &mut Picker, answer: &Value) {
    ui.strong(tr("Folder"));
    let out = crate::mirror::field(egui::TextEdit::singleline(&mut p.input))
        .hint_text("~/")
        .font(egui::TextStyle::Monospace)
        .desired_width(f32::INFINITY)
        .show(ui);
    if !p.focused || p.caret_to_end || !out.response.has_focus() {
        p.focused = true;
        out.response.request_focus();
    }
    if std::mem::take(&mut p.caret_to_end) {
        let mut state = out.state;
        let end = egui::text::CCursor::new(p.input.chars().count());
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ui.ctx(), out.response.id);
    }
    if out.response.changed() {
        p.error = None;
    }
    ui.label(
        egui::RichText::new(tr("Tab: go into the folder · Enter: open it as the vault · ↑ ↓: choose · Esc: close"))
            .small()
            .weak(),
    );
    if let Some(e) = answer.get("error").and_then(Value::as_str).or(p.error.as_deref()) {
        ui.colored_label(ui.visuals().error_fg_color, e);
    }
}

/// The folders that complete the path: a click goes into one, a double click opens it.
fn folder_list(
    ui: &mut egui::Ui,
    p: &mut Picker,
    answer: &Value,
    matches: &[Value],
    moved: bool,
    chosen: &mut PickerChoice,
) {
    crate::kinetic::show(ui, egui::ScrollArea::vertical().max_height(280.0), |ui| {
        for (i, m) in matches.iter().enumerate() {
            let name = m["name"].as_str().unwrap_or("");
            let label = if m["isVault"].as_bool() == Some(true) {
                fill(tr("{name}   (vault)"), &[("name", &name)])
            } else {
                name.to_string()
            };
            let row = ui.selectable_label(i == p.selected, label);
            if moved && i == p.selected {
                row.scroll_to_me(None);
            }
            if row.double_clicked() {
                chosen.open = m["path"].as_str().map(String::from);
            } else if row.clicked() {
                p.go_into(m);
            }
        }
        if let Some(more) = answer.get("more").and_then(Value::as_u64).filter(|n| *n > 0) {
            ui.label(
                egui::RichText::new(fill(tr("and {more} more: type more of the name"), &[("more", &more)]))
                    .small()
                    .weak(),
            );
        }
    });
}

/// The two ways out. `dialog`: whether the system offers one, and whether it is open already.
fn picker_buttons(
    ui: &mut egui::Ui,
    p: &Picker,
    answer: &Value,
    matches: &[Value],
    dialog: Option<bool>,
    chosen: &mut PickerChoice,
) {
    ui.horizontal(|ui| {
        let target = p.target(answer, matches);
        let tip = target.clone().unwrap_or_else(|| tr("No such folder").into());
        if ui.add_enabled(target.is_some(), egui::Button::new(tr("Open as vault"))).on_hover_text(tip).clicked() {
            chosen.open = target;
        }
        if let Some(waiting) = dialog {
            let label = if waiting { tr("Waiting for the system's dialog…") } else { tr("Open folder as vault…") };
            if ui
                .add_enabled(!waiting, egui::Button::new(label))
                .on_hover_text(tr("Choose the folder in the system's dialog"))
                .clicked()
            {
                chosen.system = true;
            }
        }
    });
}

/// Where a deleted file goes, said in the confirmation.
fn where_deleted(s: &pyrite_engine::Session) -> &'static str {
    use pyrite_engine::options::DeletedLocation;
    match s.options.deleted_location {
        // A temporary vault's go to the user's cache folder.
        DeletedLocation::Vault if s.vault_temporary => "It can be recovered from Pyrite's cache folder.",
        DeletedLocation::Vault => "It goes to the vault's .trash folder, where it can be recovered.",
        DeletedLocation::System => "It goes to the system's trash.",
        DeletedLocation::Permanent => "It is deleted for good: it can't be recovered.",
    }
}
