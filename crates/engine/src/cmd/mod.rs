//! The commands, one module per area. A module reads in the order it is declared: its parameters
//! ([`crate::params!`]), `specs()`, the list of its commands, then what each does.
//!
//! Its rules are tests, so that a new command can't forget one:
//!
//! - it never touches the file system: it goes through [`crate::io`], which knows what the session
//!   may read and write (`command_modules_never_touch_the_file_system`);
//! - it says what it is for, with an example that runs and can be undone
//!   (`every_command_is_documented`, `every_example_runs_and_undo_restores`);
//! - it survives any parameter (`hostile_params_never_panic`).

pub mod about;
pub mod anchors;
pub mod appearance;
pub mod bases;
pub mod bookmarks;
pub mod canvas;
pub mod canvas_arrange;
pub mod canvas_edit;
pub mod canvas_files;
pub mod caret;
pub mod chat;
pub mod composer;
pub mod convert;
pub mod cursors;
pub mod dated;
pub mod document;
pub mod dream;
pub mod edit;
pub mod embeddings;
pub mod explorer;
pub mod file;
pub mod format;
pub mod graph;
pub mod graph_settings;
pub mod heading_rename;
pub mod highlights;
pub mod hotkeys;
pub mod insert;
pub mod keymap;
pub mod language;
pub mod layout;
pub mod layouts;
pub mod lines;
pub mod links;
pub mod map;
pub mod marks;
pub mod media;
pub mod mentions;
pub mod mermaid;
pub mod nav;
pub(crate) mod newline;
pub mod note_files;
pub mod note_text;
pub mod notes;
pub mod options;
pub(crate) mod pairing;
pub mod pictures;
pub mod plugins;
pub mod preview;
pub mod props;
pub mod recorder;
pub mod recovery;
pub mod remote;
pub mod replace;
pub mod search;
pub mod search_options;
pub mod settings;
pub mod slides;
pub(crate) mod smart_lists;
pub mod sound;
pub mod spell;
pub mod table;
pub mod terminal;
pub mod text;
pub mod tools;
pub mod uri;
pub mod windows;
pub mod workspace;

use crate::{Registry, Session};

/// The full registry.
pub fn registry() -> Registry {
    let mut v = Vec::new();
    v.extend(text::specs());
    v.extend(newline::specs());
    v.extend(caret::specs());
    v.extend(keymap::specs());
    v.extend(edit::specs());
    v.extend(format::specs());
    v.extend(highlights::specs());
    v.extend(insert::specs());
    v.extend(marks::specs());
    v.extend(lines::specs());
    v.extend(table::specs());
    v.extend(links::specs());
    v.extend(composer::specs());
    v.extend(layouts::specs());
    v.extend(nav::specs());
    v.extend(notes::specs());
    v.extend(note_files::specs());
    v.extend(note_text::specs());
    v.extend(anchors::specs());
    v.extend(heading_rename::specs());
    v.extend(uri::specs());
    v.extend(canvas_edit::specs());
    v.extend(canvas_arrange::specs());
    v.extend(canvas_files::specs());
    v.extend(bases::specs());
    v.extend(media::specs());
    v.extend(pictures::specs());
    v.extend(graph_settings::specs());
    v.extend(map::specs());
    v.extend(embeddings::specs());
    v.extend(spell::specs());
    v.extend(cursors::specs());
    v.extend(preview::specs());
    v.extend(mentions::specs());
    v.extend(bookmarks::specs());
    v.extend(layout::specs());
    v.extend(props::specs());
    v.extend(search::specs());
    v.extend(search_options::specs());
    v.extend(replace::specs());
    v.extend(document::specs());
    v.extend(file::specs());
    v.extend(explorer::specs());
    v.extend(tools::specs());
    v.extend(slides::specs());
    v.extend(convert::specs());
    v.extend(about::specs());
    v.extend(dated::specs());
    v.extend(workspace::specs());
    v.extend(windows::specs());
    v.extend(terminal::specs());
    v.extend(sound::specs());
    v.extend(recorder::specs());
    v.extend(chat::specs());
    v.extend(dream::specs());
    v.extend(remote::specs());
    v.extend(appearance::specs());
    v.extend(settings::specs());
    v.extend(hotkeys::specs());
    v.extend(language::specs());
    v.extend(options::specs());
    v.extend(graph::specs());
    v.extend(canvas::specs());
    v.extend(recovery::specs());
    v.extend(mermaid::specs());
    v.extend(plugins::specs());
    Registry::new(v)
}

/// Enabled-check helpers shared by the modules.
pub fn has_selection(s: &Session) -> Option<&'static str> {
    if s.tab.sel.is_collapsed() { Some("select some text first") } else { None }
}
