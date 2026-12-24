//! Core plugins (Obsidian's Settings › Core plugins): the parts of Pyrite one can turn off, each
//! with the commands it brings. A plugin turned off takes its commands with it: they can't run
//! (`Session::run`), the palette, menus and buttons show them off with the reason
//! ([`crate::Session::why_off`]). Every plugin is on by default; the ones turned off are kept
//! with the vault (`options.json`, `disabledPlugins`).

use crate::Session;

/// A core plugin: its id (as the settings file writes it), name, what it does, and its
/// commands: ids, or prefixes ending with `.` for a whole family.
pub struct CorePlugin {
    /// Its id.
    pub id: &'static str,
    /// Its name.
    pub name: &'static str,
    /// What it does, for the settings.
    pub doc: &'static str,
    /// What goes away when it is turned off.
    pub commands: &'static [&'static str],
}

/// Why a command of a plugin turned off can't run.
pub const OFF: &str = "its core plugin is off (Settings › Core plugins)";

/// The core plugins, by name.
pub const CORE_PLUGINS: &[CorePlugin] = &[
    CorePlugin {
        id: "audio-recorder",
        name: "Audio recorder",
        doc: "The microphone recorded into the vault",
        commands: &["audio."],
    },
    CorePlugin {
        id: "backlinks",
        name: "Backlinks",
        doc: "The notes that link to the open note, in the side panel and at its foot",
        commands: &[
            "workspace.showBacklinks",
            "link.showBacklinks",
            "link.mentions",
            "link.linkMention",
            "link.setBacklinksInDocument",
            "canvas.backlinks",
        ],
    },
    CorePlugin {
        id: "bases",
        name: "Bases",
        doc: "Tables, cards and lists of notes from their properties",
        commands: &["bases."],
    },
    CorePlugin {
        id: "bookmarks",
        name: "Bookmarks",
        doc: "Notes, headings, searches and folders kept at hand",
        commands: &["bookmark.", "workspace.showBookmarks"],
    },
    CorePlugin { id: "canvas", name: "Canvas", doc: "Boards of cards joined by arrows", commands: &["canvas."] },
    CorePlugin {
        id: "daily-notes",
        name: "Daily notes",
        doc: "A note for each day, named by its date",
        commands: &[
            "tools.openDailyNote",
            "tools.previousDailyNote",
            "tools.nextDailyNote",
            "tools.setDailyNote",
            "tools.pickDailyFormat",
        ],
    },
    CorePlugin {
        id: "file-recovery",
        name: "File recovery",
        doc: "Snapshots of the notes as they are saved",
        commands: &["recovery."],
    },
    CorePlugin {
        id: "footnotes",
        name: "Footnotes view",
        doc: "The note's footnotes in the side panel",
        commands: &["workspace.showFootnotes"],
    },
    CorePlugin {
        id: "format-converter",
        name: "Format converter",
        doc: "Markdown written for other apps rewritten for this one",
        commands: &["tools.convertFormats"],
    },
    CorePlugin {
        id: "graph",
        name: "Graph view",
        doc: "The notes and their links, drawn",
        commands: &["graph.", "map.", "workspace.showLocalGraph"],
    },
    CorePlugin {
        id: "note-composer",
        name: "Note composer",
        doc: "Notes merged, and parts of a note extracted to new ones",
        commands: &["file.merge", "file.extractHeading", "link.extractSelection", "composer.setOptions"],
    },
    CorePlugin {
        id: "outgoing-links",
        name: "Outgoing links",
        doc: "The links of the open note, in the side panel",
        commands: &["workspace.showOutgoing", "link.outgoing"],
    },
    CorePlugin {
        id: "outline",
        name: "Outline",
        doc: "The open note's headings, in the side panel",
        commands: &["workspace.showOutline"],
    },
    CorePlugin {
        id: "page-preview",
        name: "Page preview",
        doc: "A link's note shown in a popover",
        commands: &["link.preview", "link.setPreviewModifier"],
    },
    CorePlugin {
        id: "properties",
        name: "Properties view",
        doc: "The vault's properties, in the side panel",
        commands: &["workspace.showProperties"],
    },
    CorePlugin {
        id: "random-note",
        name: "Random note",
        doc: "A note of the vault, by chance",
        commands: &["nav.openRandomNote"],
    },
    CorePlugin { id: "slides", name: "Slides", doc: "A note presented one slide at a time", commands: &["slides."] },
    CorePlugin {
        id: "tags",
        name: "Tags view",
        doc: "The vault's tags, in the side panel",
        commands: &["workspace.showTags"],
    },
    CorePlugin {
        id: "templates",
        name: "Templates",
        doc: "Notes inserted as templates",
        commands: &["tools.insertTemplate", "templates."],
    },
    CorePlugin {
        id: "unique-note",
        name: "Unique note creator",
        doc: "New notes named by the date and time",
        commands: &["tools.newUniqueNote", "tools.setUniqueNote", "tools.insertUniqueLink"],
    },
    CorePlugin {
        id: "word-count",
        name: "Word count",
        doc: "The note's words and characters",
        commands: &["tools.wordCount"],
    },
    CorePlugin {
        id: "workspaces",
        name: "Workspaces",
        doc: "Layouts of tabs and panels kept under a name",
        commands: &["workspaces."],
    },
];

/// The plugin a command belongs to, if any.
pub fn of_command(id: &str) -> Option<&'static CorePlugin> {
    let belongs = |c: &&str| if c.ends_with('.') { id.starts_with(c) } else { id == *c };
    CORE_PLUGINS.iter().find(|p| p.commands.iter().any(belongs))
}

/// The ribbon button a plugin adds when it is turned on, as Obsidian's: one of
/// [`crate::appearance::RIBBON`].
pub fn ribbon_button(id: &str) -> Option<&'static str> {
    Some(match id {
        "bases" => "bases.new",
        "templates" => "tools.insertTemplate",
        "random-note" => "nav.openRandomNote",
        "unique-note" => "tools.newUniqueNote",
        "audio-recorder" => "audio.toggleRecording",
        "workspaces" => "workspaces.load",
        "slides" => "slides.start",
        _ => return None,
    })
}

/// The ribbon's buttons as it shows them: those the user keeps, but a plugin's turned off.
pub fn ribbon(s: &Session) -> Vec<String> {
    s.appearance.ribbon_items.iter().filter(|id| !turned_off(s, id)).cloned().collect()
}

/// The plugin `id`.
pub fn by_id(id: &str) -> Option<&'static CorePlugin> {
    CORE_PLUGINS.iter().find(|p| p.id == id)
}

/// Whether the plugin `id` is on in this session.
pub fn is_on(s: &Session, id: &str) -> bool {
    !s.options.disabled_plugins.iter().any(|d| d == id)
}

/// Whether `command` belongs to a plugin turned off.
pub fn turned_off(s: &Session, command: &str) -> bool {
    !s.options.disabled_plugins.is_empty() && of_command(command).is_some_and(|p| !is_on(s, p.id))
}
