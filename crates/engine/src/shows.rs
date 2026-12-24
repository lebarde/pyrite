//! What the desktop window does around a command besides running it: the view it opens, the
//! dialog it asks with, what it does with the answer ([`crate::CommandSpec::shows`]). Declared
//! with the command, so that a key, a menu, the palette and a dialog all do the same, and the
//! window matches on these values instead of on command ids. The command line and agents run the
//! command alone, and get its answer.

/// What the window does around a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shows {
    /// The command palette opens.
    Palette,
    /// The Quick Switcher opens, on the answer's notes.
    QuickSwitcher,
    /// The settings open.
    Settings,
    /// The settings open on their search field (with the `query` parameter in it).
    SettingsSearch,
    /// Run without parameters, the settings open at this setting (its section).
    SettingsAt(&'static str),
    /// The answer opens as the help page.
    Help,
    /// The answer's `notes` open as the release notes.
    ReleaseNotes,
    /// The agents' window opens.
    Agents,
    /// The answer's snapshots open, to read one and put it back.
    History,
    /// The vault picker opens (at the `path` parameter, if any).
    VaultPicker,
    /// The search pane takes the keyboard.
    SearchField,
    /// Run without a `query`, the map opens with its question's field taking the keyboard.
    MapField,
    /// The chat's field takes the keyboard.
    ChatField,
    /// The chat shows the changes proposed, to accept or refuse each.
    Proposals,
    /// The answer's `text` goes to the system clipboard.
    Clipboard,
    /// The picture at the answer's `path` (in the vault) goes to the system clipboard.
    CopyPicture,
    /// The answer's `pictures` (in the vault) show full screen, from the one at `index`.
    Lightbox,
    /// The system opens what the answer names under this key (a folder in its file manager, a
    /// file in its program).
    System(&'static str),
    /// The answer's `text` (a note's, named `title`) goes to the system's share sheet, for
    /// another app ([`crate::Session::share_sheet`]).
    Share,
    /// The place the caret reached comes into view.
    Reveal,
    /// The note takes the keyboard (on a phone, the system's keyboard shows).
    Editor,
    /// The system's keyboard on the screen shows, or hides ([`crate::Session::soft_keyboard`]).
    Keyboard,
    /// The system's list of keyboards opens, for the user to pick the one that types
    /// ([`crate::Session::keyboard_chooser`]).
    KeyboardChooser,
    /// A terminal opens in a tab: only where the system lets an app start programs
    /// ([`crate::Session::terminal`]); elsewhere the command is left out of the menus.
    Terminal,
    /// The new note's name is selected in its inline title: typing replaces it.
    Title,
    /// The answer shows in a popover at the caret (a page preview).
    Popover,
    /// The note's context menu opens at the caret, as a right click there would open it.
    CaretMenu,
    /// When none of these parameters is given, the window asks for them with its own dialog
    /// instead of running the command.
    Asks(&'static [&'static str], Dialog),
    /// When this parameter isn't given, the window lets the user choose it among the answer's
    /// list, then runs the command again with it.
    Picks(&'static str, List),
}

/// A dialog the window asks with ([`Shows::Asks`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    /// The new name, typed in place of the old.
    Rename,
    /// A table's size, on a grid.
    TableSize,
    /// The consent to go on the network, after saying what it means.
    Download,
    /// A file of the computer, in the system's file dialog (its `path`).
    OpenFile,
    /// A folder of the computer, the same way (its `path`).
    OpenFolder,
    /// Export to PDF's options (the title, the page's size and side, the margins, the
    /// numbers), as Obsidian asks before it exports.
    ExportPdf,
}

/// A list the window picks from ([`Shows::Picks`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    /// The answer's `templates`.
    Templates,
    /// The vault's media, as the answer lists them (`media`).
    Media,
    /// The vault's pictures (`pictures`).
    Pictures,
    /// The vault's files (`files`).
    Files,
    /// A note's headings and blocks (`subpaths`).
    Parts,
    /// A canvas's groups (`groups`).
    Groups,
    /// The vault's folders, `""` its root (`folders`).
    Folders,
    /// The bookmarks that open (`bookmarks`).
    Bookmarks,
    /// The saved layouts (`layouts`).
    Layouts,
    /// Formats of a name by the date (`formats`).
    Formats,
    /// The format converter's conversions (`conversions`), their labels translated.
    Conversions,
    /// The core plugins (`plugins`), their names translated.
    Plugins,
    /// A highlight's colours (`colors`), their names translated.
    Colors,
    /// The apps that act on a selected text (`apps`, [`crate::Session::text_apps`]).
    TextApps,
    /// The chat's models (`models`).
    Models,
    /// The vault's kept conversations (`conversations`, with `labels`).
    Conversations,
}

impl List {
    /// The answer's key holding the list.
    pub fn key(self) -> &'static str {
        match self {
            List::Templates => "templates",
            List::Media => "media",
            List::Pictures => "pictures",
            List::Files => "files",
            List::Parts => "subpaths",
            List::Groups => "groups",
            List::Folders => "folders",
            List::Bookmarks => "bookmarks",
            List::Layouts => "layouts",
            List::Formats => "formats",
            List::Conversions => "conversions",
            List::Plugins => "plugins",
            List::Colors => "colors",
            List::TextApps => "apps",
            List::Models => "models",
            List::Conversations => "conversations",
        }
    }
}

impl Shows {
    /// Whether the window asks first rather than running the command with `params`.
    pub fn asks(self, params: &serde_json::Value) -> Option<Dialog> {
        match self {
            Shows::Asks(names, dialog) if names.iter().all(|n| params.get(n).is_none()) => Some(dialog),
            _ => None,
        }
    }

    /// The list the window picks from after the command ran with `params`.
    pub fn picks(self, params: &serde_json::Value) -> Option<List> {
        match self {
            Shows::Picks(name, list) if params.get(name).is_none() => Some(list),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_window_asks_only_for_what_is_missing() {
        let rename = Shows::Asks(&["to"], Dialog::Rename);
        assert_eq!(rename.asks(&json!({})), Some(Dialog::Rename));
        assert_eq!(rename.asks(&json!({"to": "B.md"})), None);
        let table = Shows::Asks(&["rows", "columns"], Dialog::TableSize);
        assert_eq!(table.asks(&json!({"columns": 3})), None);
        let pick = Shows::Picks("name", List::Templates);
        assert_eq!(pick.picks(&json!({})), Some(List::Templates));
        assert_eq!(pick.picks(&json!({"name": "Daily"})), None);
        assert_eq!(Shows::Palette.asks(&json!({})), None);
    }

    /// The window's habits, each declared on its command: a command id renamed or a command
    /// dropped can't silently lose its dialog.
    #[test]
    fn the_commands_the_window_shows_declare_it() {
        let reg = crate::cmd::registry();
        let shows = |id: &str| reg.get(id).and_then(|s| s.shows);
        assert_eq!(shows("workspace.commandPalette"), Some(Shows::Palette));
        assert_eq!(shows("nav.quickSwitcher"), Some(Shows::QuickSwitcher));
        assert_eq!(shows("workspace.openSettings"), Some(Shows::Settings));
        assert_eq!(shows("workspace.searchSettings"), Some(Shows::SettingsSearch));
        assert_eq!(shows("file.rename"), Some(Shows::Asks(&["to"], Dialog::Rename)));
        assert_eq!(shows("file.copyPath"), Some(Shows::Clipboard));
        assert_eq!(shows("edit.copy"), Some(Shows::Clipboard));
        assert_eq!(shows("file.showInSystemExplorer"), Some(Shows::System("folder")));
        assert_eq!(shows("workspace.toggleKeyboard"), Some(Shows::Keyboard));
        assert_eq!(shows("workspace.changeKeyboard"), Some(Shows::KeyboardChooser));
        assert_eq!(shows("canvas.addMedia"), Some(Shows::Picks("file", List::Media)));
        assert_eq!(shows("format.bold"), None);
    }
}
