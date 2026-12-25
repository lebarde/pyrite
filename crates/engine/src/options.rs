//! The vault's options that aren't looks: files and links, templates, the graph, the tabs. Saved in
//! `<vault>/.pyrite/options.json`, loaded by `vault.open`; the `files.*` and `templates.*`
//! setting commands change them, and the settings window shows them
//! ([`crate::cmd::settings::describe`]).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::appearance::NOT_SAVED;
use crate::{FileAccess, io};

const FILE: &str = "options.json";
const MAX_BYTES: usize = 64 * 1024;
/// Longest folder or format setting, in bytes.
pub const MAX_SETTING: usize = 256;
/// The longest interval between snapshots, in minutes (a day).
pub const MAX_SNAPSHOT_MINUTES: u32 = 1440;
/// The longest a snapshot is kept, in days (ten years).
pub const MAX_SNAPSHOT_DAYS: u32 = 3650;

crate::choice! {
    /// What the mouse wheel does over a canvas (Obsidian's "Default wheel behavior"); Ctrl
    /// with it, or two fingers pinched, does the other.
    pub enum CanvasWheel default Zoom {
        /// it zooms in and out
        Zoom = "zoom",
        /// it moves the board
        Pan = "pan",
    }
}

crate::choice! {
    /// Where a new note goes (Obsidian's "Default location for new notes").
    pub enum NewNoteLocation default Root {
        /// the vault's root folder
        Root = "root",
        /// the open note's folder
        Current = "current",
        /// the folder chosen for new notes (`folder`)
        Folder = "folder",
    }
}

crate::choice! {
    /// Which of several cursors stays when the others go (a caret key, Escape, a command for
    /// one place): the owner's request of 2026-12-14, back to the last placed by default.
    pub enum KeptCursor default Last {
        /// the last placed
        Last = "last",
        /// the first placed
        First = "first",
    }
}

crate::choice! {
    /// How a new tab shows its note (Obsidian's "Default view for new tabs").
    pub enum NewTabMode default Editing {
        /// in the editing view the window has (Live Preview or Source)
        Editing = "editing",
        /// in Reading view
        Reading = "reading",
    }
}

crate::choice! {
    /// How a new link names its note (Obsidian's "New link format").
    pub enum LinkFormat default Shortest {
        /// the note's name, or its path when the name leads elsewhere
        Shortest = "shortest",
        /// from the folder of the note holding the link
        Relative = "relative",
        /// from the vault's root
        Absolute = "absolute",
    }
}

crate::choice! {
    /// The order of the file explorer. Folders come first, in name order: the dates sort the
    /// notes.
    pub enum FileSort default NameAsc {
        NameAsc = "nameAsc",
        NameDesc = "nameDesc",
        ModifiedNew = "modifiedNew",
        ModifiedOld = "modifiedOld",
        CreatedNew = "createdNew",
        CreatedOld = "createdOld",
    }
}

crate::choice! {
    /// The order of the notes a search finds: the file explorer's orders, or by relevance.
    pub enum SearchSort default NameAsc {
        /// the most matches first; a name that matches counts most
        Relevance = "relevance",
        NameAsc = "nameAsc",
        NameDesc = "nameDesc",
        ModifiedNew = "modifiedNew",
        ModifiedOld = "modifiedOld",
        CreatedNew = "createdNew",
        CreatedOld = "createdOld",
    }
}

impl SearchSort {
    /// The explorer's order this is (`None`: by relevance).
    pub fn by_file(self) -> Option<FileSort> {
        Some(match self {
            SearchSort::Relevance => return None,
            SearchSort::NameAsc => FileSort::NameAsc,
            SearchSort::NameDesc => FileSort::NameDesc,
            SearchSort::ModifiedNew => FileSort::ModifiedNew,
            SearchSort::ModifiedOld => FileSort::ModifiedOld,
            SearchSort::CreatedNew => FileSort::CreatedNew,
            SearchSort::CreatedOld => FileSort::CreatedOld,
        })
    }
}

crate::choice! {
    /// Where Note Composer puts a merged note's text in the note it merges into.
    pub enum MergePlace default End {
        /// after its text
        End = "end",
        /// before its text, under its properties
        Start = "start",
    }
}

crate::choice! {
    /// What takes the place of the text Note Composer extracts to a new note.
    pub enum ExtractLeaves default Link {
        /// a link to the new note
        Link = "link",
        /// the new note embedded
        Embed = "embed",
        /// nothing
        Nothing = "none",
    }
}

crate::choice! {
    /// How a note shows its properties on top (Obsidian's "Properties in document"). In
    /// Source mode they always show as YAML.
    pub enum PropertiesDisplay default Visible {
        /// each with its type's field
        Visible = "visible",
        /// only in the properties panel
        Hidden = "hidden",
        /// as the file's YAML
        Source = "source",
    }
}

crate::choice! {
    /// Where a deleted file goes (Obsidian's "Deleted files"). The vault's `.trash` folder is
    /// Pyrite's default since its first version; Obsidian's is the system's trash.
    pub enum DeletedLocation default Vault {
        /// the system's trash
        System = "system",
        /// the vault's .trash folder
        Vault = "vault",
        /// deleted for good
        Permanent = "permanent",
    }
}

crate::choice! {
    /// Where new attachments go (Obsidian's "Default location for new attachments"). Saved as
    /// Obsidian writes it, in [`Options::attachment_folder`]: `""`, `./`, `./name`, `folder`.
    pub enum AttachmentLocation default Root {
        /// the vault's root folder
        Root = "root",
        /// the open note's folder
        Current = "current",
        /// a subfolder of the open note's folder, by its name
        Subfolder = "subfolder",
        /// a folder of the vault
        Folder = "folder",
    }
}

/// Seconds from the program's start to its first frame beyond which starting is slow
/// ([`Options::slow_startup_alert`]).
pub const SLOW_STARTUP: f64 = 3.0;

/// The subfolder for attachments, under the note's folder, until the user names one
/// (Obsidian's).
pub const ATTACHMENT_SUBFOLDER: &str = "attachments";

crate::choice! {
    /// What the vault opens on (Obsidian's "Default file to open").
    pub enum StartupFile default Last {
        /// the tabs left open (with Reopen tabs at startup)
        Last = "last",
        /// a new note
        NewNote = "new",
        /// the note chosen (`default_file`)
        File = "file",
        /// today's daily note
        Daily = "daily",
    }
}

crate::choice! {
    /// What deleting a note does with the pictures and files only it embeds (Obsidian's
    /// "Delete attachments with the note"; its default asks).
    pub enum AttachmentDeletion default Ask {
        /// the note goes; the window then asks whether they go too
        Ask = "ask",
        /// they go with the note
        Always = "always",
        /// they stay
        Never = "never",
    }
}

/// [`Options::delete_attachments`] as saved: a choice, or the switch it was until 2026-11-22.
/// The switch was saved off whether or not it was chosen (every option is written), so off
/// reads as the default, which deletes nothing without asking.
fn attachment_deletion<'de, D: serde::Deserializer<'de>>(d: D) -> Result<AttachmentDeletion, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        Choice(AttachmentDeletion),
        Switch(bool),
    }
    Ok(match Saved::deserialize(d)? {
        Saved::Choice(c) => c,
        Saved::Switch(true) => AttachmentDeletion::Always,
        Saved::Switch(false) => AttachmentDeletion::Ask,
    })
}

/// The most entries of the excluded files.
pub const MAX_EXCLUDED: usize = 100;

/// The name of a new note until the user chooses another (Settings › Files and links).
pub const DEFAULT_NOTE_NAME: &str = "Untitled";
/// Spaces in a level of indent unless the user says otherwise (a common editor default).
pub const DEFAULT_INDENT_WIDTH: usize = 4;
/// Six commands are read at a glance (the owner's choice, 2026-12-21).
const DEFAULT_COMMAND_ROWS: usize = 6;
/// Beyond, a list is no longer an offer.
pub const MAX_COMMAND_ROWS: usize = 50;
/// Wider than this, an indent is no longer a level of a list.
pub const MAX_INDENT_WIDTH: usize = 8;

/// A daily note's name by default, as Obsidian's.
pub const DAILY_FORMAT: &str = "YYYY-MM-DD";
/// A unique note's name by default, as Obsidian's Unique note creator's.
pub const UNIQUE_FORMAT: &str = "YYYYMMDDHHmm";

/// Recent searches kept, most recent first (`search.recent`).
pub const MAX_RECENT_SEARCHES: usize = 10;
/// Longest query kept among them, in characters.
pub const MAX_QUERY_CHARS: usize = 1000;

/// The search pane's options, kept with the vault as Obsidian keeps them with its workspace:
/// the order of the notes found, the query explained, the lines hidden, more context around
/// them, the recent searches.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SearchOptions {
    /// The order of the notes found (`search.setSort`).
    pub sort: SearchSort,
    /// The query is explained in words over the results (`search.setExplain`).
    pub explain: bool,
    /// Only the notes found show, not their lines (`search.setCollapsed`).
    pub collapsed: bool,
    /// Each line found shows the lines around it (`search.setContext`).
    pub context: bool,
    /// The recent searches, most recent first (`search.recent`).
    pub recent: Vec<String>,
    /// Accents aside: `e` finds `é` (`search.setIgnoreAccents`).
    pub ignore_accents: bool,
    /// Nothing by meaning under the notes the words found, though a model reads the vault (`search.setMeaning`).
    pub words_only: bool,
}

impl SearchOptions {
    /// `query` becomes the most recent search (once in the list, at most
    /// [`MAX_RECENT_SEARCHES`]).
    pub fn remember(&mut self, query: &str) {
        let q: String = query.trim().chars().take(MAX_QUERY_CHARS).collect();
        if q.is_empty() {
            return;
        }
        self.recent.retain(|r| *r != q);
        self.recent.insert(0, q);
        self.recent.truncate(MAX_RECENT_SEARCHES);
    }
}

/// The settings of a vault, kept in its `.pyrite` folder; those about the look are in
/// [`appearance`](crate::appearance). A missing one takes its default, so that a file written by an older
/// Pyrite, or by hand, is always good.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    /// The order of the file explorer.
    pub file_sort: FileSort,
    /// Renaming or moving a note rewrites the links to it; off, the window asks each time
    /// (Obsidian's default).
    pub update_links: bool,
    /// Where a new note goes.
    pub new_note_location: NewNoteLocation,
    /// The folder for new notes when the location is [`NewNoteLocation::Folder`] (vault path).
    pub new_note_folder: String,
    /// The name New Note gives (then `… 1`, `… 2` when taken).
    pub new_note_name: String,
    /// Where new attachments go: a vault folder (`""`: the root), or `./…` under the open
    /// note's folder; read through [`Options::attachment_location`].
    pub attachment_folder: String,
    /// The folder of templates (vault path; `""`: none chosen).
    pub templates_folder: String,
    /// `{{date}}` in a template (Moment-style tokens: `YYYY-MM-DD`).
    pub date_format: String,
    /// `{{time}}` in a template.
    pub time_format: String,
    /// Daily notes (Obsidian's Daily notes plugin): their folder (`""`: the root), their name's
    /// format (may hold `/` for folders by year or month), the note new ones start from.
    pub daily_folder: String,
    /// See `daily_folder`.
    pub daily_format: String,
    /// See `daily_folder`.
    pub daily_template: String,
    /// Unique notes (Obsidian's Unique note creator): the same, named down to the minute.
    pub unique_folder: String,
    /// See `unique_folder`.
    pub unique_format: String,
    /// See `unique_folder`.
    pub unique_template: String,
    /// How many links away a local graph reaches when it opens (1 to 5).
    pub local_graph_depth: usize,
    /// The graph view's forces, display and colour groups.
    pub graph: crate::graph_view::settings::GraphSettings,
    /// Opening the vault reopens the tabs that were open when it was left.
    pub restore_tabs: bool,
    /// The note the vault opens on when [`Options::startup`] says so, by vault path; "" for none.
    pub default_file: String,
    /// What the vault opens on, as chosen; read through [`Options::startup`]. Unset in files
    /// saved before 2026-11-22, when a default file was a path alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_file_type: Option<StartupFile>,
    /// How notes show their properties.
    pub properties_display: PropertiesDisplay,
    /// Note Composer: where a merged note's text goes, what an extraction leaves.
    pub merge_at: MergePlace,
    /// See `merge_at`.
    pub extract_leaves: ExtractLeaves,
    /// Note Composer: the note (a vault path, `.md` optional) the merged or extracted text is
    /// poured into (`{{content}}`, `{{fromTitle}}`, `{{newTitle}}`, `{{date}}`…); "" for none.
    pub composer_template: String,
    /// Note Composer: the window asks before a note merges into another (Obsidian's "Confirm
    /// file merge"). Agents and the command line aren't asked.
    pub confirm_merge: bool,
    /// Note Composer: the level of the headings Split Note by Headings makes notes of (1 to 6;
    /// 2: the `##` parts, as Split by Heading's usual choice).
    pub split_level: usize,
    /// Focus Mode: the paragraphs other than the caret's are dimmed.
    pub focus_dim: bool,
    /// Focus Mode: text can be deleted (off: only writing forward, like a writing sprint).
    pub focus_allow_delete: bool,
    /// Focus Mode: the caret's line stays in the middle of the screen (typewriter scrolling).
    pub focus_typewriter: bool,
    /// Strict line breaks (Obsidian's setting, owner's request 2026-11-03): Reading view and
    /// the exports join a paragraph's lines, as Markdown does; a line ending with two spaces
    /// (or `\\`) breaks, a blank line starts a new paragraph. Off: every line break shows.
    pub strict_line_breaks: bool,
    /// How a new link names its note.
    pub new_link_format: LinkFormat,
    /// New links are written `[[Note]]` (else `[Note](Note.md)`).
    pub use_wikilinks: bool,
    /// Enter continues a list and ends it on an empty item; numbered lists keep counting.
    pub smart_lists: bool,
    /// A link opened in a new tab shows at once (off: the tab waits behind).
    pub focus_new_tabs: bool,
    /// Vertical lines mark the levels of indented lines.
    pub indent_guides: bool,
    /// A heading can hide its section.
    pub fold_headings: bool,
    /// A list item can hide what is nested under it.
    pub fold_lists: bool,
    /// HTML on the clipboard is pasted as Markdown.
    pub convert_html: bool,
    /// A `pyrite://` link may name an address to open when it is done (`x-success`, `x-error`).
    pub uri_callbacks: bool,
    /// The notes that link to a note are listed at its foot, under its text.
    pub backlinks_in_document: bool,
    /// The Quick Switcher lists only the vault's files (off: also the names links give that no
    /// note has yet, which a pick creates), as Obsidian's "Show existing only".
    pub switcher_existing_only: bool,
    /// The Quick Switcher lists the attachments too (pictures, PDFs, sound…), as Obsidian's
    /// "Show attachments".
    pub switcher_attachments: bool,
    /// Page preview: where hovering a link shows its preview without Mod held (Obsidian's
    /// "Require Ctrl to trigger page preview", off), by source ([`crate::cmd::preview::SOURCES`]).
    pub preview_without_mod: Vec<String>,
    /// Starting took longer than [`SLOW_STARTUP`]: the status bar says how long (Obsidian's
    /// "Slow startup alert", off).
    pub slow_startup_alert: bool,
    /// The plugins turned off, by id ([`crate::plugins`]), among those that are on at first.
    pub disabled_plugins: Vec<String>,
    /// The modules turned on, by id, among those that are off at first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub enabled_plugins: Vec<String>,
    /// How a new tab shows its note.
    pub new_tab_mode: NewTabMode,
    /// Whether pictures from the internet load.
    pub remote_pictures: crate::remote::RemotePictures,
    /// Typing an opening bracket or quote writes its closing one.
    pub auto_pair_brackets: bool,
    /// Typing a Markdown mark over a selection wraps it; `**` and `` ` `` close themselves.
    pub auto_pair_markdown: bool,
    /// Notes keep the theme's width (`--line-width`) instead of filling the pane.
    pub readable_length: bool,
    /// A rendered table wider than the readable line takes the room it needs, up to the pane's
    /// width, before its cells wrap (owner's request, 2026-12-14).
    pub wide_tables: bool,
    /// The editing views number the note's lines in a margin.
    pub line_numbers: bool,
    /// Right-to-left: a note's properties go from the right (Obsidian 1.15.1). Lines go their
    /// own way whatever it is (`Document::direction`).
    pub rtl: bool,
    /// Tab writes a tab character (else [`Options::indent_width`] spaces).
    pub indent_tabs: bool,
    /// Which cursor stays when several go back to one.
    pub kept_cursor: KeptCursor,
    /// The caret keys without Shift move every cursor, as Obsidian's do; off (the default,
    /// the owner's rule of 2026-11-13), they leave one cursor and move it.
    pub move_all_cursors: bool,
    /// Rows a list of commands shows while typing, in the palette and in the chat (1 to
    /// [`MAX_COMMAND_ROWS`]).
    pub command_rows: usize,
    /// How many spaces a level of indent is, written or removed (1 to [`MAX_INDENT_WIDTH`]).
    pub indent_width: usize,
    /// File recovery: minutes between two snapshots of a note (0: at every save).
    pub snapshot_minutes: u32,
    /// File recovery: days a snapshot is kept.
    pub snapshot_days: u32,
    /// The commands whose key differs from the default, by id, with their key (`""`: none).
    pub hotkeys: BTreeMap<String, String>,
    /// The keys commands have besides their own (`hotkeys.add`), by id.
    pub more_hotkeys: BTreeMap<String, Vec<String>>,
    /// The file explorer shows the active note: its folders open, its row scrolled to.
    pub auto_reveal: bool,
    /// Deleting a file asks first.
    pub confirm_delete: bool,
    /// What deleting a note does with the files it embeds that no other note names
    /// (`files.setDeleteAttachments`).
    #[serde(deserialize_with = "attachment_deletion")]
    pub delete_attachments: AttachmentDeletion,
    /// The file explorer lists every file (off: only those Pyrite opens or shows).
    pub show_all_types: bool,
    /// Where a deleted file goes.
    pub deleted_location: DeletedLocation,
    /// Files kept out of search, the graph and unlinked mentions, and put last among
    /// suggestions: a path's start (`Archive/`), or a `/regular expression/`
    /// ([`crate::excluded`]).
    pub excluded: Vec<String>,
    /// The way of typing in the editor (Obsidian's "Vim key bindings", and Pyrite's other
    /// keymaps: `docs/keymaps.md`).
    pub keymap: crate::keymap::Keymap,
    /// A card dragged or resized on a canvas snaps to the grid.
    pub canvas_snap_grid: bool,
    /// … and to the other cards' edges and centres.
    pub canvas_snap_objects: bool,
    /// Where a new canvas goes (Obsidian's "Default location for new canvas files"): the
    /// vault's root, the open file's folder, or `canvas_folder`.
    pub canvas_location: NewNoteLocation,
    /// See `canvas_location`.
    pub canvas_folder: String,
    /// What the wheel does over a canvas.
    pub canvas_wheel: CanvasWheel,
    /// The search pane's options and recent searches.
    pub search: SearchOptions,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            file_sort: FileSort::NameAsc,
            // Off, as in Obsidian 1.15.1: the links follow when the user says so. A vault's saved
            // options keep what they had (every option is written).
            update_links: false,
            new_note_location: NewNoteLocation::Root,
            new_note_folder: String::new(),
            new_note_name: DEFAULT_NOTE_NAME.into(),
            attachment_folder: String::new(),
            templates_folder: String::new(),
            date_format: "YYYY-MM-DD".into(),
            time_format: "HH:mm".into(),
            daily_folder: String::new(),
            daily_format: DAILY_FORMAT.into(),
            daily_template: String::new(),
            unique_folder: String::new(),
            unique_format: UNIQUE_FORMAT.into(),
            unique_template: String::new(),
            local_graph_depth: 2,
            graph: Default::default(),
            restore_tabs: true,
            default_file: String::new(),
            default_file_type: None,
            properties_display: PropertiesDisplay::Visible,
            merge_at: MergePlace::End,
            extract_leaves: ExtractLeaves::Link,
            composer_template: String::new(),
            confirm_merge: true,
            split_level: 2,
            focus_dim: false,
            focus_allow_delete: true,
            focus_typewriter: false,
            strict_line_breaks: false,
            new_link_format: LinkFormat::Shortest,
            use_wikilinks: true,
            smart_lists: true,
            focus_new_tabs: true,
            indent_guides: true,
            fold_headings: true,
            fold_lists: true,
            convert_html: true,
            uri_callbacks: false,
            backlinks_in_document: false,
            switcher_existing_only: false,
            switcher_attachments: true,
            preview_without_mod: vec!["reading".into()],
            slow_startup_alert: false,
            disabled_plugins: Vec::new(),
            enabled_plugins: Vec::new(),
            new_tab_mode: NewTabMode::Editing,
            remote_pictures: crate::remote::RemotePictures::Ask,
            auto_pair_brackets: true,
            auto_pair_markdown: true,
            readable_length: true,
            wide_tables: true,
            line_numbers: false,
            rtl: false,
            indent_tabs: true,
            kept_cursor: KeptCursor::Last,
            move_all_cursors: false,
            command_rows: DEFAULT_COMMAND_ROWS,
            indent_width: DEFAULT_INDENT_WIDTH,
            snapshot_minutes: 5,
            snapshot_days: 7,
            hotkeys: BTreeMap::new(),
            more_hotkeys: BTreeMap::new(),
            auto_reveal: true,
            confirm_delete: true,
            delete_attachments: AttachmentDeletion::Ask,
            // Pyrite listed every file before the setting existed (Obsidian's default is off).
            show_all_types: true,
            deleted_location: DeletedLocation::Vault,
            excluded: Vec::new(),
            keymap: crate::keymap::Keymap::Default,
            canvas_snap_grid: true,
            canvas_snap_objects: true,
            canvas_location: NewNoteLocation::Root,
            canvas_folder: String::new(),
            canvas_wheel: CanvasWheel::Zoom,
            search: SearchOptions::default(),
        }
    }
}

impl Options {
    /// A new note's name: the one chosen, else "Untitled" in the interface's language, as
    /// Obsidian names it ("Sans titre" in French).
    pub fn new_note_name(&self) -> String {
        if self.new_note_name == DEFAULT_NOTE_NAME {
            pyrite_i18n::tr(DEFAULT_NOTE_NAME).to_string()
        } else {
            self.new_note_name.clone()
        }
    }

    /// What the vault opens on: the choice, else (a file saved before it existed) the default
    /// file when one was given.
    pub fn startup(&self) -> StartupFile {
        self.default_file_type.unwrap_or(if self.default_file.is_empty() {
            StartupFile::Last
        } else {
            StartupFile::File
        })
    }

    /// Where new attachments go, and the folder's name for a subfolder or a folder (`""`
    /// otherwise).
    pub fn attachment_location(&self) -> (AttachmentLocation, &str) {
        let f = self.attachment_folder.trim();
        match f.strip_prefix('.') {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => match rest.trim_matches('/') {
                "" => (AttachmentLocation::Current, ""),
                name => (AttachmentLocation::Subfolder, name),
            },
            _ if f.trim_matches('/').is_empty() => (AttachmentLocation::Root, ""),
            _ => (AttachmentLocation::Folder, f.trim_matches('/')),
        }
    }

    /// Save into the vault's settings folder ([`crate::Session::settings_dir`]). Best effort:
    /// the change is made either way; the report says whether it was saved.
    pub fn save(&self, access: &FileAccess, settings: Option<&Path>) -> Value {
        let Some(root) = settings else { return json!({"saved": false, "reason": NOT_SAVED}) };
        match io::write_json::<Options>(access, &root.join(FILE), MAX_BYTES, self) {
            Ok(_) => json!({"saved": true}),
            Err(e) => json!({"saved": false, "reason": e.to_string()}),
        }
    }

    /// The vault's options, from its settings folder (the defaults when it has none, or for
    /// what can't be read).
    pub fn load(access: &FileAccess, root: &Path) -> (Options, Value) {
        match io::read_json::<Options>(access, &root.join(FILE), MAX_BYTES) {
            Ok(Some(o)) => (o.clamped(), json!({"loaded": true})),
            Ok(None) => (Options::default(), json!({"loaded": false})),
            Err(e) => (Options::default(), json!({"loaded": false, "problems": [e.to_string()]})),
        }
    }

    /// The file is the user's to edit: oversized strings are dropped.
    fn clamped(mut self) -> Options {
        let d = Options::default();
        for (field, default) in [
            (&mut self.new_note_folder, d.new_note_folder),
            (&mut self.new_note_name, d.new_note_name),
            (&mut self.attachment_folder, d.attachment_folder),
            (&mut self.templates_folder, d.templates_folder),
            (&mut self.date_format, d.date_format),
            (&mut self.time_format, d.time_format),
            (&mut self.daily_folder, d.daily_folder),
            (&mut self.daily_format, d.daily_format),
            (&mut self.daily_template, d.daily_template),
            (&mut self.unique_folder, d.unique_folder),
            (&mut self.unique_format, d.unique_format),
            (&mut self.unique_template, d.unique_template),
            (&mut self.default_file, d.default_file),
        ] {
            if field.len() > MAX_SETTING {
                *field = default;
            }
        }
        // A note named by the date needs a format.
        if self.daily_format.trim().is_empty() {
            self.daily_format = DAILY_FORMAT.into();
        }
        if self.unique_format.trim().is_empty() {
            self.unique_format = UNIQUE_FORMAT.into();
        }
        // A name the file system can't take, or none: the default.
        let name = self.new_note_name.trim();
        if name.is_empty() || pyrite_model::forbidden_name_char(name).is_some() || name.starts_with('.') {
            self.new_note_name = DEFAULT_NOTE_NAME.into();
        }
        // An entry that can't be read is dropped, the others keep working.
        let excluded = std::mem::take(&mut self.excluded).into_iter().take(MAX_EXCLUDED);
        self.excluded = excluded.filter(|e| crate::excluded::check(e).is_ok()).collect();
        self.indent_width = self.indent_width.clamp(1, MAX_INDENT_WIDTH);
        self.command_rows = self.command_rows.clamp(1, MAX_COMMAND_ROWS);
        // Recent searches: the empty, the too long and the repeated go.
        let recent = std::mem::take(&mut self.search.recent);
        for q in recent.iter().rev() {
            if q.chars().count() <= MAX_QUERY_CHARS {
                self.search.remember(q);
            }
        }
        self.local_graph_depth = self.local_graph_depth.clamp(1, crate::graph_view::MAX_DEPTH);
        self.graph = std::mem::take(&mut self.graph).clamped();
        self.snapshot_minutes = self.snapshot_minutes.min(MAX_SNAPSHOT_MINUTES);
        self.snapshot_days = self.snapshot_days.clamp(1, MAX_SNAPSHOT_DAYS);
        // What isn't a key is dropped, the command keeps its default.
        let keys = std::mem::take(&mut self.hotkeys).into_iter().take(crate::hotkeys::MAX_HOTKEYS);
        self.hotkeys = keys
            .filter_map(|(id, key)| {
                let kept = if key.is_empty() { Some(key) } else { crate::hotkeys::canonical(&key) };
                kept.map(|k| (id, k))
            })
            .collect();
        let more = std::mem::take(&mut self.more_hotkeys).into_iter().take(crate::hotkeys::MAX_HOTKEYS);
        self.more_hotkeys = more
            .filter_map(|(id, keys)| {
                let mut kept: Vec<String> = Vec::new();
                for key in keys.iter().filter_map(|k| crate::hotkeys::canonical(k)) {
                    if !kept.contains(&key) && kept.len() < crate::hotkeys::MAX_MORE_KEYS {
                        kept.push(key);
                    }
                }
                (!kept.is_empty()).then_some((id, kept))
            })
            .collect();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file is the user's to edit: what isn't a key is dropped.
    #[test]
    fn a_bad_hotkey_in_the_file_is_dropped() {
        let o: Options = serde_json::from_str(r#"{"hotkeys": {"a.b": "k", "c.d": "mod+k", "e.f": ""}}"#).unwrap();
        let o = o.clamped();
        assert_eq!(o.hotkeys.get("a.b"), None);
        assert_eq!(o.hotkeys.get("c.d").map(String::as_str), Some("Mod+K"));
        assert_eq!(o.hotkeys.get("e.f").map(String::as_str), Some(""));
        let o: Options =
            serde_json::from_str(r#"{"moreHotkeys": {"a.b": ["k", "alt+j", "Alt+J"], "c.d": ["x"]}}"#).unwrap();
        let o = o.clamped();
        assert_eq!(o.more_hotkeys.get("a.b"), Some(&vec!["Alt+J".to_string()]));
        assert_eq!(o.more_hotkeys.get("c.d"), None);
    }

    /// The attachments' folder, as Obsidian writes it, read as a location.
    #[test]
    fn the_attachment_folder_is_read_as_a_location() {
        let read = |f: &str| {
            let o = Options { attachment_folder: f.into(), ..Options::default() };
            let (location, name) = o.attachment_location();
            (location, name.to_string())
        };
        assert_eq!(read(""), (AttachmentLocation::Root, String::new()));
        assert_eq!(read("/"), (AttachmentLocation::Root, String::new()));
        assert_eq!(read("./"), (AttachmentLocation::Current, String::new()));
        assert_eq!(read("."), (AttachmentLocation::Current, String::new()));
        assert_eq!(read("./img"), (AttachmentLocation::Subfolder, "img".into()));
        assert_eq!(read("assets/pics"), (AttachmentLocation::Folder, "assets/pics".into()));
        assert_eq!(read(".hidden"), (AttachmentLocation::Folder, ".hidden".into()));
    }

    /// Default file to open was a path alone: one given reads as a specific file.
    #[test]
    fn an_old_default_file_reads_as_a_specific_file() {
        let read = |json: &str| serde_json::from_str::<Options>(json).unwrap().startup();
        assert_eq!(read(r#"{"defaultFile": "Home.md"}"#), StartupFile::File);
        assert_eq!(read(r#"{"defaultFile": ""}"#), StartupFile::Last);
        assert_eq!(read(r#"{"defaultFile": "Home.md", "defaultFileType": "daily"}"#), StartupFile::Daily);
    }

    /// Delete attachments was a switch: on reads as always, off as the default (ask).
    #[test]
    fn the_old_delete_attachments_switch_is_read() {
        let read = |json: &str| serde_json::from_str::<Options>(json).unwrap().delete_attachments;
        assert_eq!(read(r#"{"deleteAttachments": true}"#), AttachmentDeletion::Always);
        assert_eq!(read(r#"{"deleteAttachments": false}"#), AttachmentDeletion::Ask);
        assert_eq!(read(r#"{"deleteAttachments": "never"}"#), AttachmentDeletion::Never);
        assert_eq!(read("{}"), AttachmentDeletion::Ask);
    }
}
