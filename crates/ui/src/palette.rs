//! The command palette (Mod+Shift+P) and the Quick Switcher (Mod+O) in one window: fuzzy
//! rows of commands or notes, the form of a command that needs parameters, and lists a command
//! answered with (templates, folders to move a note into, the vault's media for a canvas).

use std::sync::Arc;

use egui::{Align2, Color32, FontId, Key, Modifiers, Sense, vec2};
use pyrite_engine::extend::{Param, ParamKind};
use pyrite_engine::shows::Shows;
use pyrite_engine::style::{ComputedStyle, Node, State};
use pyrite_i18n::{Lang, fill, tr};
use serde_json::{Value, json};

use crate::dock::{Mode, modes};
use crate::look::{Look, color};
use crate::pairs::Pairs;
use crate::{App, icons, look, params};

/// Rows Page Up / Page Down move in the command palette.
pub(crate) const PALETTE_PAGE: usize = 8;

/// The command palette's state while it is open.
#[derive(Default)]
pub(crate) struct Palette {
    /// The Quick Switcher (notes) instead of the commands.
    pub(crate) notes: bool,
    /// In its place at the right, with the chat ([`crate::dock`]), not in a window of its own.
    pub(crate) docked: bool,
    /// The Quick Switcher's files matching `query`, read once per query, and the names links
    /// give that no note has.
    pub(crate) found: Option<(String, Vec<String>, Vec<String>)>,
    pub(crate) query: String,
    pub(crate) selected: usize,
    /// Scroll the selected row into view at the next frame.
    pub(crate) reveal: bool,
    /// A command that needs parameters: its id and the form being filled.
    pub(crate) params: Option<(&'static str, Vec<params::Field>)>,
    /// What the form's command runs with besides its fields, which go into it; `true`: under
    /// `answers`, as a module that asked a question waits for them.
    pub(crate) base: Option<(Value, bool)>,
    /// The form's first field took the keyboard.
    pub(crate) form_focused: bool,
    pub(crate) error: Option<String>,
    /// A list to choose from instead of the commands (the templates of Insert Template).
    pub(crate) choices: Option<Choices>,
    /// A list of folders the arrows move in: what it was filtered by, while the field shows the
    /// folder the arrows reached (to type on from it). `None`: the field filters.
    pub(crate) filter: Option<String>,
    /// The field changed by the arrows: its caret goes to its end.
    pub(crate) caret_to_end: bool,
    /// A folder typed that doesn't exist yet, to create once confirmed.
    pub(crate) confirm: Option<String>,
    /// The chat was asked for, by its name.
    pub(crate) to_chat: bool,
}
/// What a command answered with a list: choosing an item runs `command` with `{param: item}`
/// added to `base`.
pub(crate) struct Choices {
    pub(crate) command: &'static str,
    pub(crate) param: &'static str,
    pub(crate) hint: &'static str,
    pub(crate) items: Vec<String>,
    pub(crate) base: Value,
    /// Items are folders: show each whole (`""` is the vault's root), not as a name in a folder.
    pub(crate) folders: bool,
    /// A setting's options, as the settings show them (`items` are their labels, translated):
    /// choosing one runs `command` with its parameters instead of `{param: item}`.
    pub(crate) options: Vec<(String, Value)>,
}
/// What a move asked from the palette takes (`vault.moveFile`'s `from`, `files.moveDragged`'s
/// `paths`): `None` for no move; a file's name, or `Some(None)` for several.
pub(crate) fn moved(base: &Value) -> Option<Option<String>> {
    // The file's name: after the last `/`, or the last `\` of a Windows path.
    let name = |p: &str| p.rsplit(['/', '\\']).next().unwrap_or(p).to_string();
    if let Some(from) = base.get("from").and_then(Value::as_str) {
        return Some(Some(name(from)));
    }
    match base.get("paths")?.as_array()?.as_slice() {
        [one] => Some(one.as_str().map(name)),
        _ => Some(None),
    }
}

/// The last commands run listed when nothing is typed (the owner's choice, 2026-12-21).
const RECENT: usize = 5;

/// A command found for what is typed.
struct Found<'a> {
    /// A name of it holds what is typed as it is.
    whole: bool,
    weight: f64,
    score: i32,
    spec: &'a pyrite_engine::CommandSpec,
}

/// The files of `canvas.addMedia`'s answer.
pub(crate) fn media_list(r: &Value) -> Vec<String> {
    r.get("media")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|m| m.as_str().map(String::from))
        .collect()
}
/// The commands made for keys and agents: the palette lists them when they are searched for.
pub(crate) const SEARCHED_ONLY: &[&str] = pyrite_engine::hotkeys::KEY_LOCATIONS;

/// The window's width, its distance from the top, the list's height.
const WIDTH: f32 = 560.0;
const TOP: f32 = 60.0;
const LIST_HEIGHT: f32 = 360.0;
/// Where the height of a row at the last frame is kept: rows that go up from their field stand
/// on it by that.
const ROW_PITCH: &str = "palette-row-pitch";
/// On a narrow window: between the palette and the window's edges.
const PHONE_MARGIN: f32 = 8.0;
/// On a narrow window: the room the palette leaves above it, and its field takes.
const PHONE_ROOM: f32 = 140.0;
/// In a command's form: the room left to the names, and a field's width at most.
const PARAM_NAMES: f32 = 130.0;
const PARAM_FIELD: f32 = 320.0;
/// Between a row's icon and its label, and its label and where the command lives.
const ICON_GAP: f32 = 8.0;
const LOCATION_GAP: f32 = 12.0;

/// What choosing a row does.
enum Pick {
    Command(&'static str),
    Note(String),
    Choice(String),
    /// The Quick Switcher's query, a note to create (`folder/name` in that folder).
    Create(String),
    /// A folder typed in a list of folders, to create (once confirmed) and choose.
    CreateFolder(String),
    /// What was typed, a question to the assistant.
    Ask(String),
}

/// A row of the list.
struct Item {
    pick: Pick,
    icon: &'static str,
    label: String,
    location: String,
    shortcut: String,
    example: &'static str,
    params: bool,
    enabled: bool,
}

impl Item {
    fn new(icon: &'static str, pick: Pick) -> Item {
        Item {
            pick,
            icon,
            label: String::new(),
            location: String::new(),
            shortcut: String::new(),
            example: "",
            params: false,
            enabled: true,
        }
    }
}

/// The icon of a Quick Switcher's row, by its file's kind.
fn file_icon(name: &str) -> &'static str {
    match pyrite_engine::model::split_extension(name).1.to_ascii_lowercase().as_str() {
        "md" => "file-text",
        "canvas" => "canvas",
        "base" => "base",
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" => "image",
        "mp3" | "wav" | "ogg" | "m4a" | "flac" => "music",
        "mp4" | "webm" | "mov" | "mkv" => "film",
        _ => "file-text",
    }
}

/// A folder as typed in a list of folders: no `/` at its ends (`""`, the vault's root).
fn typed_folder(q: &str) -> &str {
    q.trim().trim_matches('/')
}

/// The rows of a list of choices (templates, media, folders) for `q`. Folders typed with a
/// `/` are a path: the folders it begins (then a folder typed that doesn't exist, a last row
/// creates it).
fn choice_items(c: &Choices, q: &str) -> Vec<Item> {
    let icon = if c.folders { "folder" } else { "template" };
    let mut ranked: Vec<(i32, &String)> = if c.folders && q.contains('/') {
        let path = q.trim().trim_start_matches('/').to_lowercase();
        c.items
            .iter()
            .filter(|t| format!("{}/", t.to_lowercase()).starts_with(&path) || t.to_lowercase().starts_with(&path))
            .map(|t| (0, t))
            .collect()
    } else {
        c.items.iter().filter_map(|t| pyrite_engine::fuzzy::score(q, t).map(|m| (m.score, t))).collect()
    };
    if !q.is_empty() {
        ranked.sort_by_key(|a| std::cmp::Reverse(a.0));
    }
    let row = |(_, t): (i32, &String)| {
        let (folder, name) = if c.folders {
            ("", if t.is_empty() { "/" } else { t.as_str() })
        } else {
            pyrite_engine::model::split_folder(t)
        };
        Item { label: name.to_string(), location: folder.to_string(), ..Item::new(icon, Pick::Choice(t.clone())) }
    };
    ranked.into_iter().map(row).collect()
}

/// Up, Down, Page Up and Page Down move the selection, within `last`. In a list that goes
/// `upward` from its field, Up goes on to the next row.
fn palette_keys(ctx: &egui::Context, pal: &mut Palette, last: usize, upward: bool) {
    let (page, down) = (PALETTE_PAGE as isize, if upward { -1isize } else { 1 });
    let moves = ctx.input_mut(|i| {
        [
            (i.consume_key(Modifiers::NONE, Key::ArrowDown), down),
            (i.consume_key(Modifiers::NONE, Key::ArrowUp), -down),
            (i.consume_key(Modifiers::NONE, Key::PageDown), page * down),
            (i.consume_key(Modifiers::NONE, Key::PageUp), -page * down),
        ]
    });
    for (pressed, by) in moves {
        if pressed {
            pal.selected = pal.selected.saturating_add_signed(by).min(last);
            pal.reveal = true;
        }
    }
    pal.selected = pal.selected.min(last);
}

/// A row's style.
fn item_style(look: &mut Look, selected: bool, hovered: bool, enabled: bool) -> Arc<ComputedStyle> {
    let classes: &[&str] = if selected { &["is-selected"] } else { &[] };
    let state = match (enabled, hovered) {
        (false, _) => State::DISABLED,
        (true, true) => State::HOVER,
        (true, false) => 0,
    };
    look.style(&[Node::new("palette"), Node::with("item", classes).state(state)])
}

impl App {
    /// Open the palette as the Quick Switcher, or asking for a command's parameters.
    pub(crate) fn open_switcher(&mut self) {
        self.palette = Some(Palette { notes: true, ..Palette::default() });
    }

    pub(crate) fn ask_params(&mut self, id: &'static str, json: &str) {
        let form = self.form(id, json);
        self.palette = Some(Palette { params: Some((id, form)), ..Palette::default() });
    }

    /// Ask for the parameters `asked` of command `id` only, the others being given: each starts with
    /// what `params` says of it.
    pub(crate) fn ask_some(&mut self, id: &'static str, params: &Value, asked: &[String]) {
        let mut form = self.form_of(id, &params.to_string());
        form.retain(|f| asked.contains(&f.name));
        // One asked for is asked for: left empty, the command says what is wrong.
        form.iter_mut().for_each(|f| f.required = true);
        let base = Some((params.clone(), false));
        self.palette = Some(Palette { params: Some((id, form)), base, ..Palette::default() });
    }

    /// Ask what a module's command answered it must know first (`pyrite_engine::extend::asking`),
    /// then run it again. `false`: it asked nothing.
    pub(crate) fn ask_questions(&mut self, id: &'static str, answer: &Value) -> bool {
        let asked = answer.get("ask").and_then(|a| serde_json::from_value::<Vec<_>>(a.clone()).ok());
        let Some(questions) = asked.filter(|q: &Vec<Param>| !q.is_empty()) else { return false };
        let base = answer.get("params").cloned().unwrap_or_else(|| json!({}));
        // One thing to choose: a list to choose from, as the templates'.
        if let [Param { name, kind: ParamKind::Choice(of), .. }] = questions.as_slice() {
            let mut given = base.get("answers").and_then(Value::as_object).cloned().unwrap_or_default();
            let mut option = |one: &String| {
                given.insert(name.clone(), json!(one));
                (one.clone(), json!({"answers": given}))
            };
            let choices = Choices {
                command: id,
                param: "",
                hint: self.session.registry().get(id).map_or("", |s| s.label),
                items: of.clone(),
                options: of.iter().map(&mut option).collect(),
                base,
                folders: false,
            };
            self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
            return true;
        }
        let shape = pyrite_engine::plugins::shape_of(&questions);
        let form = params::form(&shape, &Value::Null);
        self.palette = Some(Palette { params: Some((id, form)), base: Some((base, true)), ..Palette::default() });
        true
    }

    /// What the palette lists for command `id` rather than a form: a setting's options as the
    /// settings dialog shows them (`appearance.setScheme`: Light, Dark, System), or the list a
    /// menu or a bar offers (`format.heading`: the levels). `None` when there is none.
    pub(crate) fn palette_choices(&self, id: &'static str) -> Option<Choices> {
        fn walk(v: &Value, id: &str, out: &mut Vec<(String, Value)>) {
            match v {
                Value::Object(o) => {
                    let is_choice = o.get("kind").and_then(Value::as_str) == Some("choice")
                        && o.get("command").and_then(Value::as_str) == Some(id);
                    if is_choice {
                        for opt in o.get("options").and_then(Value::as_array).into_iter().flatten() {
                            let label = opt.get("label").and_then(Value::as_str).unwrap_or_default();
                            let params = opt.get("params").cloned().unwrap_or(Value::Null);
                            let literal = opt.get("literal").and_then(Value::as_bool).unwrap_or(false);
                            let shown = if literal { label.to_string() } else { tr(label).to_string() };
                            if !out.iter().any(|(l, _)| *l == shown) {
                                out.push((shown, params));
                            }
                        }
                    } else {
                        o.values().for_each(|c| walk(c, id, out));
                    }
                }
                Value::Array(a) => a.iter().for_each(|c| walk(c, id, out)),
                _ => {}
            }
        }
        let mut options = Vec::new();
        walk(&pyrite_engine::cmd::settings::describe(&self.session), id, &mut options);
        // The lists the window's menus and bars offer for the commands that aren't settings.
        let fixed: Vec<(&str, Value)> = match id {
            "format.heading" => crate::bars::HEADINGS.iter().map(|(l, n)| (*l, json!({"level": n}))).collect(),
            "table.alignColumn" => [("Align left", "left"), ("Align center", "center"), ("Align right", "right")]
                .iter()
                .map(|(l, a)| (*l, json!({"align": a})))
                .collect(),
            "search.setSort" => crate::shell::search_sorts().map(|(l, o)| (l, json!({"order": o}))).collect(),
            "files.setSort" => crate::shell::SORTS.iter().map(|(l, o)| (*l, json!({"order": o}))).collect(),
            "file.resolveConflict" => [("Keep both", "both"), ("Keep mine", "mine"), ("Keep the other", "disk")]
                .iter()
                .map(|(l, k)| (*l, json!({"keep": k})))
                .collect(),
            "workspace.focusGroup" => [
                ("Pane on the Left", "left"),
                ("Pane on the Right", "right"),
                ("Pane Above", "up"),
                ("Pane Below", "down"),
            ]
            .iter()
            .map(|(l, side)| (*l, json!({"side": side})))
            .collect(),
            "appearance.stepFontSize" => [("Larger Text", "larger"), ("Smaller Text", "smaller")]
                .iter()
                .map(|(l, step)| (*l, json!({"step": step})))
                .collect(),
            "diagram.insert" => crate::bars::DIAGRAMS.iter().map(|(l, k)| (*l, json!({"kind": k}))).collect(),
            _ => Vec::new(),
        };
        options.extend(fixed.into_iter().map(|(l, p)| (tr(l).to_string(), p)));
        if options.is_empty() {
            return None;
        }
        let label = self.session.registry().get(id).map_or("", |s| s.label);
        Some(Choices {
            command: id,
            param: "",
            hint: label,
            items: options.iter().map(|(l, _)| l.clone()).collect(),
            base: json!({}),
            folders: false,
            options,
        })
    }

    /// The form a command of the palette asks with: filled from its example, which shows what it takes.
    /// A module's starts empty, without what only an agent gives (its `answers`): what it asks for,
    /// its descriptions say.
    fn form_of(&self, id: &str, given: &str) -> Vec<params::Field> {
        if !id.starts_with(pyrite_engine::extend::PREFIX) {
            return self.form(id, given);
        }
        let mut form = self.form(id, given);
        form.retain(|f| f.kind != params::Kind::Json);
        // (What is said of each is for an agent: a person is shown it in their language, or not.)
        let lang = pyrite_i18n::language();
        for f in &mut form {
            f.shown = tr(&f.shown).to_string();
            if lang != Lang::En {
                f.note = pyrite_i18n::tr_in(lang, None, &f.note).unwrap_or_default().to_string();
            }
        }
        form
    }

    /// The parameter form of a command, filled from `json`.
    pub(crate) fn form(&self, id: &str, json: &str) -> Vec<params::Field> {
        let shape = self.session.registry().get(id).and_then(|s| s.shape.clone()).unwrap_or_default();
        params::form(&shape, &serde_json::from_str(json).unwrap_or(Value::Null))
    }

    /// Choose the folder to move a file into: `vault.moveFile` answers the vault's folders, the
    /// same list as from the palette (`Shows::Picks`).
    pub(crate) fn ask_move(&mut self, path: String) {
        let params = json!({"from": path});
        match self.session.run("vault.moveFile", &params) {
            Ok(answer) => {
                self.choose_from("vault.moveFile", "folder", pyrite_engine::shows::List::Folders, &params, &answer)
            }
            Err(e) => self.session.status = e.to_string(),
        }
    }

    /// Choose a folder to move several files and folders into (`files.moveDragged`).
    pub(crate) fn ask_move_many(&mut self, paths: Vec<String>) {
        let items = self
            .session
            .run("vault.folders", &json!({}))
            .ok()
            .and_then(|r| r.get("folders").and_then(Value::as_array).cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|f| f.as_str().map(String::from))
            .collect();
        let choices = Choices {
            command: "files.moveDragged",
            param: "folder",
            hint: "Move to a folder…",
            items,
            base: json!({"paths": paths}),
            folders: true,
            options: Vec::new(),
        };
        self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
    }

    /// Choose a medium of the vault to put on the canvas (`canvas.addMedia`), at `base`'s place.
    pub(crate) fn choose_media(&mut self, items: Vec<String>, base: Value) {
        let choices = Choices {
            command: "canvas.addMedia",
            param: "file",
            hint: "Choose a picture, PDF, sound or video of the vault…",
            items,
            base,
            folders: false,
            options: Vec::new(),
        };
        self.palette = Some(Palette { choices: Some(choices), ..Palette::default() });
    }

    pub(crate) fn palette(&mut self, ctx: &egui::Context) {
        let Some(mut pal) = self.palette.take() else { return };
        let mut open = true;
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            // Asking to create a folder: back to the field, as typed.
            if pal.confirm.take().is_some() {
                self.dialog_focus.closed("palette-confirm");
            } else if pal.params.take().is_none() {
                open = false;
                self.wide &= !pal.docked;
            }
            pal.error = None;
        }
        if open && self.has_two_modes(&pal) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
            ctx.request_repaint();
            return self.go_to_chat(&pal.query);
        }
        let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));

        if let Some((id, mut form)) = pal.params.take() {
            open = self.palette_params(ctx, &mut pal, id, &mut form, enter);
            if open && pal.params.is_none() {
                pal.params = Some((id, form));
            }
        } else {
            open &= self.palette_list(ctx, &mut pal, enter);
        }
        if let Some(ask) = self.switched.take() {
            self.palette = None;
            return self.panel_ask(ask);
        }
        if open {
            self.palette = Some(pal);
        }
    }

    /// The palette's commands for `q`. Nothing typed: the pinned ones, the last ones run, then
    /// the others. Something typed: those that hold it as it is before those that hold its
    /// letters here and there; in each, those the person runs from here, by how often and how
    /// lately ([`pyrite_engine::habits`]), then the others by how well they match.
    pub(crate) fn palette_commands(&self, q: &str) -> Vec<&pyrite_engine::CommandSpec> {
        let listed =
            // One way to do one thing: a command reached through another isn't listed.
            self.session.registry().all().iter().filter(|spec| spec.palette && crate::menu::offered(&self.session, spec));
        if q.is_empty() {
            let (pinned, recent) = (&self.session.appearance.pinned_commands, self.session.habits.recent());
            let recent = recent.get(..RECENT).unwrap_or(recent);
            let place = |id: &str| {
                let first = pinned.iter().chain(recent).position(|p| p == id);
                first.unwrap_or(usize::MAX)
            };
            let mut all: Vec<_> = listed.map(|spec| (place(spec.id), spec)).collect();
            all.retain(|(place, spec)| *place < usize::MAX || !SEARCHED_ONLY.contains(&spec.location));
            all.sort_by_key(|(place, _)| *place);
            return all.into_iter().map(|(_, spec)| spec).collect();
        }
        let typed = pyrite_engine::fuzzy::sort_key(q.trim());
        let now = pyrite_engine::clock::seconds();
        let mut found: Vec<Found> = listed
            .filter_map(|spec| {
                // The label in the user's language first, then the English one and the id.
                let names = [(tr(spec.label), 10), (spec.label, 5), (spec.id, 0)];
                let score = names
                    .iter()
                    .filter_map(|(name, more)| Some(pyrite_engine::fuzzy::score(q, name)?.score.saturating_add(*more)))
                    .max()?;
                let whole = names.iter().any(|(name, _)| pyrite_engine::fuzzy::sort_key(name).contains(&typed));
                let weight = self.session.habits.weight(spec.id, now).unwrap_or(0.0);
                Some(Found { whole, weight, score, spec })
            })
            .collect();
        found.sort_by(|a, b| b.whole.cmp(&a.whole).then(b.weight.total_cmp(&a.weight)).then(b.score.cmp(&a.score)));
        found.into_iter().map(|f| f.spec).collect()
    }

    /// The list: its rows, the keys that move in it, the window, what was chosen. `false` when
    /// a command ran (the palette closes).
    pub(crate) fn palette_list(&mut self, ctx: &egui::Context, pal: &mut Palette, enter: bool) -> bool {
        if pal.confirm.is_some() {
            return self.palette_confirm(ctx, pal, enter);
        }
        let q = pal.filter.as_ref().unwrap_or(&pal.query).to_lowercase();
        let items = match &pal.choices {
            Some(c) => {
                let mut items = choice_items(c, &q);
                // A folder typed that the vault hasn't: a last row creates it.
                let typed = typed_folder(&pal.query);
                if c.folders && pal.filter.is_none() && !typed.is_empty() && !c.items.iter().any(|f| f == typed) {
                    items.push(Item {
                        label: tr("Create folder {folder}").replace("{folder}", &format!("{typed}/")),
                        ..Item::new("folder-plus", Pick::CreateFolder(typed.to_string()))
                    });
                }
                items
            }
            None if pal.notes => self.palette_notes(pal, &q),
            None => {
                let mut items = self.palette_rows_of_commands(&q);
                // Last, so that Enter takes it only when no command matches.
                let typed = pal.query.trim();
                if self.has_two_modes(pal) && self.session.vault_root.is_some() && !typed.is_empty() {
                    let label = tr("Ask the assistant").to_string();
                    items.push(Item { label, ..Item::new("chat", Pick::Ask(typed.to_string())) });
                }
                items
            }
        };
        let before = pal.selected;
        palette_keys(ctx, pal, items.len().saturating_sub(1), self.upward(pal));
        // In a list of folders, the arrows write the folder reached in the field, the list
        // staying as it was filtered: from there one types on, a new folder in it.
        let folders = pal.choices.as_ref().is_some_and(|c| c.folders);
        if folders
            && pal.selected != before
            && let Some(Item { pick: Pick::Choice(folder), .. }) = items.get(pal.selected)
        {
            pal.filter.get_or_insert_with(|| pal.query.clone());
            pal.query = format!("{folder}/");
            pal.caret_to_end = true;
        }
        let chosen = self.palette_window(ctx, pal, &items).or(enter.then_some(pal.selected));
        pal.reveal = false;
        if pal.to_chat {
            self.go_to_chat(&pal.query);
            return false;
        }
        match chosen.and_then(|i| items.get(i)) {
            Some(item) if item.enabled => self.palette_pick(pal, item),
            _ => true,
        }
    }

    /// The Quick Switcher's rows: the vault's notes, asked once per query.
    fn palette_notes(&mut self, pal: &mut Palette, q: &str) -> Vec<Item> {
        if pal.found.as_ref().is_none_or(|(fq, _, _)| fq.as_str() != q) {
            let answer = match self.session.vault_root {
                Some(_) => self.session.run("nav.quickSwitcher", &json!({"query": q})).ok(),
                None => None,
            };
            let list = |key: &str| -> Vec<String> {
                let values = answer.as_ref().and_then(|v| v.get(key)).and_then(Value::as_array);
                values.into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
            };
            pal.found = Some((q.to_string(), list("notes"), list("unresolved")));
        }
        let (notes, missing) = pal.found.as_ref().map_or((&[][..], &[][..]), |(_, f, m)| (f.as_slice(), m.as_slice()));
        let mut items: Vec<Item> = notes
            .iter()
            .map(|path| {
                let (folder, name) = pyrite_engine::model::split_folder(path);
                Item {
                    label: name.strip_suffix(".md").unwrap_or(name).to_string(),
                    location: folder.to_string(),
                    ..Item::new(file_icon(name), Pick::Note(path.clone()))
                }
            })
            .collect();
        // The names links give that no note has (Show existing only off): picked, created.
        items.extend(missing.iter().map(|name| {
            let (folder, base) = pyrite_engine::model::split_folder(name);
            Item {
                label: base.to_string(),
                location: folder.trim_end_matches('/').to_string(),
                shortcut: tr("Not created yet").to_string(),
                ..Item::new("new", Pick::Create(name.clone()))
            }
        }));
        // A name no note has yet: a last row creates it, as Obsidian's "create" (the only row,
        // Enter creates it).
        let typed = pal.query.trim().trim_matches('/');
        let exists = |i: &Item| match &i.pick {
            Pick::Note(path) => path.strip_suffix(".md").unwrap_or(path).eq_ignore_ascii_case(typed),
            Pick::Create(name) => name.eq_ignore_ascii_case(typed),
            _ => false,
        };
        if !typed.is_empty()
            && self.session.vault_root.is_some()
            && !items.iter().any(|i| i.label.eq_ignore_ascii_case(typed) || exists(i))
        {
            let (folder, name) = pyrite_engine::model::split_folder(typed);
            items.push(Item {
                label: tr("Create {name}").replace("{name}", name),
                location: folder.trim_end_matches('/').to_string(),
                ..Item::new("new", Pick::Create(typed.to_string()))
            });
        }
        items
    }

    /// The commands' rows. Found by a query, those that can run come first, each kind in the
    /// order of their scores: the row chosen at once is one Enter runs (« tab » chose Redo,
    /// greyed, before Insert Table).
    fn palette_rows_of_commands(&self, q: &str) -> Vec<Item> {
        let mut items: Vec<Item> = self
            .palette_commands(q)
            .into_iter()
            .map(|spec| Item {
                label: tr(spec.label).to_string(),
                location: tr(spec.location).to_string(),
                // A touch screen has no keys to press (a computer keeps them shown).
                shortcut: if self.look.finger { String::new() } else { self.session.key_shown(spec).to_string() },
                example: spec.example,
                params: params::needs_params(spec.shape.as_ref()),
                enabled: self.session.why_off(spec).is_none(),
                ..Item::new(spec.icon, Pick::Command(spec.id))
            })
            .collect();
        // As many as are read at a glance: typing says which (Settings › General).
        let mut shown = self.session.options.command_rows;
        if q.is_empty() {
            let pinned = self.session.appearance.pinned_commands.len();
            shown = shown.max(pinned.saturating_add(self.session.habits.recent().len().min(RECENT)));
        } else {
            items.sort_by_key(|item| !item.enabled);
        }
        items.truncate(shown);
        items
    }

    /// Whether the rows go up from the field, the best row nearest it: wherever the field is at
    /// the bottom, in their place at the right as the chat's is (owner's request, 2026-12-12),
    /// and on a phone, over the keyboard.
    fn upward(&self, pal: &Palette) -> bool {
        pal.docked || self.compact
    }

    /// The window: the field, then the rows. The row clicked, if any.
    /// Under the top of the window; on a narrow one (a phone's, #35, M14), as Obsidian's: at the
    /// bottom, over the keyboard, its field under the list, where the thumb is. In its place at
    /// the right, beside the chat: the field at the bottom, as the chat's, the rows going up
    /// from it.
    fn palette_window(&mut self, ctx: &egui::Context, pal: &mut Palette, items: &[Item]) -> Option<usize> {
        let mut clicked = None;
        let phone = self.compact;
        let room = ctx.content_rect();
        // The list takes what the window leaves it, the field and margins aside.
        let list = if phone { LIST_HEIGHT.min(room.height() - PHONE_ROOM).max(80.0) } else { LIST_HEIGHT };
        let upward = self.upward(pal);
        let two_modes = self.has_two_modes(pal);
        let mut to_chat = false;
        self.palette_frame(ctx, pal.docked, tr("Commands"), |app, ui| {
            if two_modes {
                to_chat = modes(ui, &mut app.look, Mode::Commands).is_some();
            }
            if upward && !phone {
                let foot = crate::frame::panel(egui::Panel::bottom("palette-foot")).frame(egui::Frame::NONE);
                foot.show(ui, |ui| {
                    ui.add_space(4.0);
                    app.palette_field(ui, pal);
                });
                clicked = app.palette_rows(ui, pal, items, ui.available_height(), true);
            } else if phone {
                clicked = app.palette_rows(ui, pal, items, list, true);
                app.palette_field(ui, pal);
            } else {
                app.palette_field(ui, pal);
                clicked = app.palette_rows(ui, pal, items, list, false);
            }
        });
        pal.to_chat = to_chat;
        clicked
    }

    /// `add` where the palette shows: at the right over the note when `docked`, else (and on a
    /// phone) in a window named `id`.
    fn palette_frame(
        &mut self,
        ctx: &egui::Context,
        docked: bool,
        id: &str,
        add: impl FnOnce(&mut Self, &mut egui::Ui),
    ) {
        if docked && !self.compact {
            return self.over_the_note(ctx, add);
        }
        let (width, anchor) = self.palette_place(ctx);
        egui::Window::new(id)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .default_width(width)
            .min_width(width)
            .max_width(width)
            .anchor(anchor.0, anchor.1)
            .show(ctx, |ui| crate::mirror::from_right(ui, crate::mirror::window(), |ui| add(self, ui)));
    }

    /// The palette's width and where it stands: under the top of the window; on a narrow one,
    /// at the bottom.
    fn palette_place(&self, ctx: &egui::Context) -> (f32, (Align2, egui::Vec2)) {
        if self.compact {
            let width = (ctx.content_rect().width() - 2.0 * PHONE_MARGIN).max(120.0);
            (width, (Align2::CENTER_BOTTOM, egui::vec2(0.0, -PHONE_MARGIN)))
        } else {
            (WIDTH, (Align2::CENTER_TOP, egui::vec2(0.0, TOP)))
        }
    }

    /// A folder typed that doesn't exist (`Palette::confirm`): the palette asks before creating
    /// it, showing it whole, and what moves into it. Enter (or the focused button) creates it
    /// and chooses it; Escape goes back to the field. `false` once it ran.
    fn palette_confirm(&mut self, ctx: &egui::Context, pal: &mut Palette, enter: bool) -> bool {
        let Some(folder) = pal.confirm.clone() else { return true };
        let moving = pal.choices.as_ref().and_then(|c| moved(&c.base));
        let mut create = enter;
        let mut cancel = false;
        self.palette_frame(ctx, pal.docked, "palette-confirm", |app, ui| {
            let question = match &moving {
                Some(Some(name)) => fill(tr("Create this folder and move {name} into it?"), &[("name", name)]),
                Some(None) => tr("Create this folder and move the selection into it?").to_string(),
                None => tr("Create this folder?").to_string(),
            };
            ui.label(question);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let side = ui.text_style_height(&egui::TextStyle::Body);
                let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
                icons::paint("folder-plus", ui.painter(), rect, ui.visuals().text_color());
                ui.label(egui::RichText::new(format!("{folder}/")).strong());
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let label = if moving.is_some() { tr("Create and move") } else { tr("Create") };
                let yes = ui.button(label);
                app.dialog_focus.default_button("palette-confirm", &yes);
                create |= yes.clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if cancel {
            pal.confirm = None;
            self.dialog_focus.closed("palette-confirm");
            return true;
        }
        if !create {
            return true;
        }
        pal.confirm = None;
        self.dialog_focus.closed("palette-confirm");
        if let Err(e) = self.run_with("vault.newFolder", json!({"path": folder})) {
            self.session.status = e.to_string();
            return true;
        }
        let item = Item::new("folder", Pick::Choice(folder));
        self.palette_pick(pal, &item)
    }

    fn palette_field(&mut self, ui: &mut egui::Ui, pal: &mut Palette) {
        let input = self.look.style(&[Node::new("palette"), Node::new("input")]);
        let hint = match &pal.choices {
            Some(c) => tr(c.hint),
            None if pal.notes => tr("Type a note name…"),
            None => tr("Type a command…"),
        };
        // With two modes, Tab isn't egui's, to go to the next widget.
        let two_modes = self.has_two_modes(pal);
        let field = egui::TextEdit::singleline(&mut pal.query).hint_text(hint).lock_focus(two_modes);
        let edit = if pal.docked {
            let edit = crate::chat::boxed(ui, &mut self.look, egui::Id::new("palette-field"), field);
            ui.add_space(6.0);
            edit
        } else {
            let field = crate::mirror::field(field).font(self.look.font(&input)).margin(look::inset(&input));
            ui.add(field.desired_width(f32::INFINITY))
        };
        // Taken back only when lost: asked at every frame, it interrupted the keyboard at every
        // frame (a phone's came and went).
        if !edit.has_focus() {
            edit.request_focus();
        }
        if edit.changed() {
            pal.selected = 0;
            pal.reveal = true;
            pal.filter = None;
        }
        // Written by the arrows: typing goes on at its end.
        if std::mem::take(&mut pal.caret_to_end)
            && let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), edit.id)
        {
            let end = egui::text::CCursor::new(pal.query.chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
            state.store(ui.ctx(), edit.id);
        }
    }

    /// Only the rows in view are drawn (the Quick Switcher lists every note: 20,000 rows took
    /// 90 ms a frame); the others are skipped over by the height of the rows drawn, and the
    /// selected row is always drawn so it can be scrolled to. `upward`: the first row at the
    /// bottom, the rows standing on it.
    fn palette_rows(
        &mut self,
        ui: &mut egui::Ui,
        pal: &Palette,
        items: &[Item],
        height: f32,
        upward: bool,
    ) -> Option<usize> {
        let mut clicked = None;
        let mut pitch: Option<f32> = None;
        let mut area = egui::ScrollArea::vertical().max_height(height);
        if upward {
            // Fewer rows than room: they stand at the bottom of the panel, by the room their
            // height at the last frame leaves (a phone's window is only as tall as they are).
            let last = ui.data(|d| d.get_temp::<f32>(egui::Id::new(ROW_PITCH))).unwrap_or(0.0);
            let rows = last * items.len() as f32;
            if last > 0.0 && rows < height {
                if !self.compact {
                    ui.add_space(height - rows);
                }
                area = area.max_height(rows);
            }
            area = area.stick_to_bottom(true);
        }
        let order: Box<dyn Iterator<Item = (usize, &Item)>> =
            if upward { Box::new(items.iter().enumerate().rev()) } else { Box::new(items.iter().enumerate()) };
        crate::kinetic::show_viewport(ui, area, |ui, view| {
            let mut rows = crate::in_view::InView::new(view);
            for (idx, item) in order {
                let selected = idx == pal.selected;
                if !rows.shows(ui, pitch, selected && pal.reveal) {
                    continue;
                }
                let row_top = ui.cursor().min.y;
                let Some(resp) = self.palette_row(ui, item, selected, &pal.query) else { continue };
                if selected && pal.reveal {
                    resp.scroll_to_me(None);
                }
                if resp.clicked() {
                    clicked = Some(idx);
                }
                let drawn = rows.drawn(ui, row_top);
                pitch.get_or_insert(drawn);
            }
            rows.end(ui);
        });
        if let Some(p) = pitch {
            ui.data_mut(|d| d.insert_temp(egui::Id::new(ROW_PITCH), p));
        }
        clicked
    }

    /// One row: icon, label (the characters the query matched in bold, `span.match`), where it
    /// lives, its key. `None`: the theme hides it.
    fn palette_row(&mut self, ui: &mut egui::Ui, item: &Item, selected: bool, q: &str) -> Option<egui::Response> {
        let base = item_style(&mut self.look, selected, false, item.enabled);
        if base.hidden {
            return None;
        }
        let (pad, border) = (base.padding, base.border_width);
        // As tall as a finger needs, on a touch screen (Obsidian's rows are, on a phone).
        let h = self.look.target(base.font_size * base.line_height + pad.top + pad.bottom + border.top + border.bottom);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        // Named, for a screen reader: the row's label, selected or not.
        let label = item.label.clone();
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, item.enabled, selected, &label)
        });
        let style = item_style(&mut self.look, selected, resp.hovered(), item.enabled);
        look::paint_box(ui.painter(), rect, &style);
        let inner = egui::Rect::from_min_max(
            rect.min + vec2(style.padding.left + style.border_width.left, 0.0),
            rect.max - vec2(style.padding.right + style.border_width.right, 0.0),
        );
        // The icon, the label and where the command is from the row's start; the keys at its
        // end: turned in a right-to-left window.
        let rtl = crate::mirror::window();
        let way = if rtl { -1.0 } else { 1.0 };
        let (start, end) = if rtl { (inner.right(), inner.left()) } else { (inner.left(), inner.right()) };
        let mid = inner.center().y;
        let side = style.font_size * 1.1;
        let icon_rect = egui::Rect::from_center_size(egui::pos2(start + way * side / 2.0, mid), vec2(side, side));
        icons::paint(item.icon, ui.painter(), icon_rect, look::tint(style.color, &style));
        let x = start + way * (side + ICON_GAP);
        let font = self.look.font(&style);
        let matched = match item.pick {
            Pick::Create(_) | Pick::Ask(_) => Vec::new(),
            _ => pyrite_engine::fuzzy::score(q, &item.label).map(|m| m.chars).unwrap_or_default(),
        };
        // The keys keep their room; the label gives way to them.
        let kbd = self.look.style(&[Node::new("palette"), Node::new("item"), Node::new("kbd")]);
        let keys = if item.shortcut.is_empty() { String::new() } else { crate::bars::key_label(&item.shortcut) };
        let keys = ui.painter().layout_no_wrap(keys, self.look.font(&kbd), color(kbd.color));
        let keys_w = keys.size().x;
        let keys_x = if rtl { end } else { end - keys_w };
        ui.painter().galley(egui::pos2(keys_x, mid - keys.size().y / 2.0), keys, Color32::PLACEHOLDER);
        let room = ((end - x) * way - keys_w - LOCATION_GAP).max(0.0);
        let mut job = if matched.is_empty() {
            egui::text::LayoutJob::simple_singleline(item.label.clone(), font, color(style.color))
        } else {
            let classes: &[&str] = if selected { &["is-selected"] } else { &[] };
            let strong =
                self.look.style(&[Node::new("palette"), Node::with("item", classes), Node::with("span", &["match"])]);
            let plain = egui::TextFormat::simple(font, color(style.color));
            let bold = egui::TextFormat::simple(self.look.font(&strong), color(strong.color));
            // Runs of matched characters and of the others, each in its format.
            let mut job = egui::text::LayoutJob::default();
            let mut run = String::new();
            let mut run_matched = false;
            for (i, c) in item.label.chars().enumerate() {
                let m = matched.contains(&i);
                if m != run_matched && !run.is_empty() {
                    job.append(&std::mem::take(&mut run), 0.0, if run_matched { bold.clone() } else { plain.clone() });
                }
                run_matched = m;
                run.push(c);
            }
            job.append(&run, 0.0, if run_matched { bold } else { plain });
            job
        };
        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
        let galley = ui.painter().layout_job(job);
        let label_w = galley.size().x;
        let label_x = if rtl { x - label_w } else { x };
        ui.painter().galley(egui::pos2(label_x, mid - galley.size().y / 2.0), galley, Color32::PLACEHOLDER);
        // Where it lives, when there is room left.
        let loc = self.look.style(&[Node::new("palette"), Node::new("item"), Node::with("span", &["location"])]);
        let place = ui.painter().layout_no_wrap(item.location.clone(), self.look.font(&loc), color(loc.color));
        if label_w + LOCATION_GAP + place.size().x <= room {
            let left = x + way * (label_w + LOCATION_GAP);
            let left = if rtl { left - place.size().x } else { left };
            ui.painter().galley(egui::pos2(left, mid - place.size().y / 2.0), place, Color32::PLACEHOLDER);
        }
        Some(resp)
    }

    /// Act on the row chosen. `false` when something ran (the palette closes); `true` when it
    /// stays, to ask for the command's parameters.
    fn palette_pick(&mut self, pal: &mut Palette, item: &Item) -> bool {
        let stays = self.palette_do(pal, item);
        if !stays {
            // A command that lists what to choose from lists it where it was run.
            if let Some(next) = self.palette.as_mut().filter(|p| !p.notes) {
                next.docked = pal.docked;
            }
            self.editor.reveal = true;
        }
        stays
    }

    fn palette_do(&mut self, pal: &mut Palette, item: &Item) -> bool {
        match &item.pick {
            Pick::Ask(text) => self.ask_assistant(text),
            Pick::Note(path) => self.run("file.open", json!({"path": path})),
            Pick::CreateFolder(folder) => {
                pal.confirm = Some(folder.clone());
                return true;
            }
            Pick::Create(typed) => {
                let (folder, name) = pyrite_engine::model::split_folder(typed);
                let params = if folder.is_empty() {
                    json!({"name": name, "newTab": false})
                } else {
                    json!({"name": name, "folder": folder.trim_end_matches('/'), "newTab": false})
                };
                self.run("file.new", params);
            }
            Pick::Choice(value) => {
                if let Some(c) = &pal.choices {
                    self.wide &= !pal.docked;
                    let mut params = c.base.clone();
                    let option = c.items.iter().position(|i| i == value).and_then(|i| c.options.get(i));
                    if let Some(o) = params.as_object_mut() {
                        match option.and_then(|(_, p)| p.as_object()) {
                            Some(chosen) => o.extend(chosen.clone()),
                            None => {
                                o.insert(c.param.to_string(), json!(value));
                            }
                        }
                    }
                    self.run(c.command, params);
                }
            }
            Pick::Command(id) => {
                let id = *id;
                self.session.command_ran(id);
                // Some have a dialog of their own (App::run opens it).
                let own = self.session.registry().get(id).and_then(|s| s.shows);
                if item.params && !matches!(own, Some(Shows::Asks(..))) {
                    // A setting's choice: its options, as the settings show them.
                    if let Some(choices) = self.palette_choices(id) {
                        pal.choices = Some(choices);
                        pal.query.clear();
                        pal.selected = 0;
                        return true;
                    }
                    // Ask for the parameters, starting from the command's example.
                    pal.params = Some((
                        id,
                        self.form_of(
                            id,
                            if id.starts_with(pyrite_engine::extend::PREFIX) { "{}" } else { item.example },
                        ),
                    ));
                    pal.error = None;
                    return true;
                }
                // Before it runs: it may be the one that shows the chat.
                self.wide &= !pal.docked;
                self.run(id, json!({}));
            }
        }
        false
    }

    /// The parameters of a command, as a form. Returns `false` once it ran.
    pub(crate) fn palette_params(
        &mut self,
        ctx: &egui::Context,
        pal: &mut Palette,
        id: &'static str,
        form: &mut [params::Field],
        enter: bool,
    ) -> bool {
        let (label, doc) =
            self.session.registry().get(id).map_or(("", String::new()), |s| (tr(s.label), s.params.clone()));
        let faint = self.look.style(&[Node::new("palette"), Node::new("item"), Node::with("span", &["location"])]);
        let mut run = enter;
        self.palette_frame(ctx, pal.docked, "palette-params", |app, ui| {
            ui.label(egui::RichText::new(label).strong());
            let faint_text =
                |t: &str| egui::RichText::new(t.to_string()).font(app.look.font(&faint)).color(color(faint.color));
            if form.is_empty() {
                ui.label(faint_text(&doc));
            }
            let names: Vec<String> = form.iter().map(param_name).collect();
            let rows = Pairs::of(ui, names.iter().map(String::as_str), PARAM_NAMES);
            // The fields take what their names leave them.
            let width = rows.left(ui).clamp(80.0, PARAM_FIELD);
            for (i, (f, name)) in form.iter_mut().zip(&names).enumerate() {
                let resp = rows.row(
                    ui,
                    |ui| {
                        ui.label(name);
                    },
                    |ui| {
                        let column = |ui: &mut egui::Ui| {
                            let resp = param_field(ui, f, i, width);
                            if !f.note.is_empty() {
                                ui.label(faint_text(&f.note));
                            }
                            resp
                        };
                        ui.allocate_ui_with_layout(egui::vec2(width, 0.0), crate::mirror::column(), column).inner
                    },
                );
                // The first field takes the keyboard when the form opens.
                if i == 0 && !pal.form_focused {
                    resp.request_focus();
                    pal.form_focused = true;
                }
            }
            if let Some(err) = &pal.error {
                ui.colored_label(ui.visuals().error_fg_color, err);
            }
            ui.horizontal(|ui| {
                if ui.button(label).clicked() {
                    run = true;
                }
                ui.label(faint_text(tr("Enter runs it · Escape goes back")));
            });
        });
        if !run {
            return true;
        }
        let params = match params::params(form) {
            Ok(v) => match &pal.base {
                Some((base, answers)) => with_base(base, v, *answers),
                None => v,
            },
            Err(e) => {
                pal.error = Some(e);
                return true;
            }
        };
        match self.run_with(id, params) {
            Ok(_) => {
                self.wide &= !pal.docked;
                self.editor.reveal = true;
                false
            }
            Err(e) => {
                pal.error = Some(e.to_string());
                true
            }
        }
    }
}

/// A form's `fields` put in the parameters `base`, or under their `answers`.
fn with_base(base: &Value, fields: Value, answers: bool) -> Value {
    let mut all = base.as_object().cloned().unwrap_or_default();
    match fields {
        // Those given before stay: one question may lead to another.
        Value::Object(fields) if answers => {
            let mut given = all.get("answers").and_then(Value::as_object).cloned().unwrap_or_default();
            given.extend(fields);
            all.insert("answers".into(), Value::Object(given));
        }
        Value::Object(fields) => all.extend(fields),
        _ => {}
    }
    Value::Object(all)
}

/// A parameter's name in a command's form, and that it may be left out.
fn param_name(f: &params::Field) -> String {
    let name = f.shown.clone();
    if f.required { name } else { fill(tr("{name} (optional)"), &[("name", &name)]) }
}

/// The `i`-th field of a command's form, by its kind, `width` wide.
fn param_field(ui: &mut egui::Ui, f: &mut params::Field, i: usize, width: f32) -> egui::Response {
    match &f.kind {
        params::Kind::Bool => {
            let mut on = f.value == "true";
            let r = ui.checkbox(&mut on, "");
            if r.changed() {
                f.value = on.to_string();
            }
            r
        }
        params::Kind::Choice(options) => {
            let shown = if f.value.is_empty() { tr("(default)") } else { f.value.as_str() }.to_string();
            let list = egui::ComboBox::from_id_salt(("param", i)).selected_text(shown);
            list.show_ui(ui, |ui| {
                if !f.required {
                    ui.selectable_value(&mut f.value, String::new(), tr("(default)"));
                }
                for o in options {
                    ui.selectable_value(&mut f.value, o.clone(), o.as_str());
                }
            })
            .response
        }
        params::Kind::Lines => {
            // Enter runs the command, as in the other fields: Shift+Enter makes a line.
            let edit = egui::TextEdit::multiline(&mut f.value)
                .desired_width(width)
                .desired_rows(3)
                .return_key(egui::KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter));
            ui.add(crate::mirror::field(edit))
        }
        kind => {
            let mono = matches!(kind, params::Kind::Json | params::Kind::Path);
            let edit = egui::TextEdit::singleline(&mut f.value).desired_width(width).hint_text(f.default.as_str());
            let edit = crate::mirror::field(edit);
            ui.add(if mono { edit.font(FontId::monospace(13.0)) } else { edit })
        }
    }
}

#[cfg(test)]
mod tests {
    use pyrite_engine::Session;
    use pyrite_engine::model::Document;

    /// Found by a query, the commands that can run come before the greyed ones: « tab » in a
    /// note without a table nor anything to redo.
    #[test]
    fn the_commands_that_can_run_come_first() {
        let mut app = crate::App::new(Session::new(Document::new()));
        app.session.options.command_rows = pyrite_engine::options::MAX_COMMAND_ROWS;
        let items = app.palette_rows_of_commands("tab");
        let enabled: Vec<bool> = items.iter().map(|i| i.enabled).collect();
        assert!(enabled.contains(&true) && enabled.contains(&false), "both kinds: {enabled:?}");
        let first_off = enabled.iter().position(|e| !e).unwrap_or(enabled.len());
        assert!(enabled[first_off..].iter().all(|e| !e), "none that can run after a greyed one: {enabled:?}");
        assert!(items.first().is_some_and(|i| i.enabled), "the row chosen at once runs");
    }

    /// Owner's request (2026-12-21): the palette learns. « term » offers the terminal's settings
    /// until Open Terminal was run from it; what holds « term » as it is stays before what has
    /// its letters here and there, however often that ran. As many rows as the setting says, the
    /// last five commands run when nothing is typed.
    #[test]
    fn the_commands_run_come_first_for_what_they_hold() {
        let mut s = Session::new(Document::new());
        s.terminal = true;
        let mut app = crate::App::new(s);
        let ids = |app: &crate::App, q: &str| -> Vec<&'static str> {
            let id = |i: &super::Item| if let super::Pick::Command(id) = i.pick { id } else { "" };
            app.palette_rows_of_commands(q).iter().map(id).collect()
        };
        let before = ids(&app, "term");
        assert_eq!(before.len(), 6);
        assert_ne!(before.first(), Some(&"terminal.open"));
        for _ in 0..3 {
            app.session.command_ran("terminal.open");
            app.session.command_ran("format.strikethrough");
        }
        assert_eq!(ids(&app, "term").first(), Some(&"terminal.open"));
        // « bold » is in its own command; its letters are in others, one of them just run.
        let scattered = app.palette_commands("bold").iter().map(|c| c.id).find(|id| !id.contains("old")).unwrap();
        app.session.command_ran(scattered);
        assert_eq!(ids(&app, "bold").first(), Some(&"format.bold"));

        for id in ["file.new", "graph.open", "format.bold", "format.italic", "format.code"] {
            app.session.command_ran(id);
        }
        let last = ["format.code", "format.italic", "format.bold", "graph.open", "file.new"];
        let nothing = ids(&app, "");
        assert_eq!((nothing.get(..5), nothing.len()), (Some(&last[..]), 6));
        app.session.options.command_rows = 3;
        assert_eq!((ids(&app, "").len(), ids(&app, "term").len()), (5, 3));
    }

    /// The keys of the commands (Ctrl+Z, Alt+↓…) show at a computer's rows; on a touch screen
    /// without a keyboard they are noise, so the rows carry none.
    #[test]
    fn a_touch_screen_shows_no_shortcuts() {
        let shown = |app: &crate::App| -> Vec<String> {
            app.palette_rows_of_commands("").into_iter().map(|i| i.shortcut).filter(|keys| !keys.is_empty()).collect()
        };
        let computer = crate::App::new(Session::new(Document::new()));
        let phone = crate::App::new(Session::new(Document::new())).touch_screen();
        assert!(!shown(&computer).is_empty(), "a computer shows the keys of its commands");
        assert!(shown(&phone).is_empty(), "a touch screen shows none: {:?}", shown(&phone));
    }
}
