//! Slides (Obsidian's core plugin): the open note shown one slide at a time over the whole
//! window, cut at its `---` lines (a thematic break outside code), its properties left out.
//! The presentation is the session's ([`Presentation`]): the window draws the slide it holds,
//! an agent can turn the pages too. The slides are the note as it was when it started.

use serde_json::{Value, json};

use crate::params::NoParams;
use crate::{Binding, CmdError, CmdResult, CommandSpec, Session, params};

/// Most slides one presentation holds (a longer note's last slide holds the rest).
pub const MAX_SLIDES: usize = 2_000;

/// A note being presented.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Presentation {
    /// The note's title, for the window to name it.
    pub title: String,
    /// Each slide's Markdown, as written.
    pub slides: Vec<String>,
    /// The slide shown.
    pub index: usize,
}

impl Presentation {
    /// The slide shown, as Markdown.
    pub fn slide(&self) -> &str {
        self.slides.get(self.index).map_or("", String::as_str)
    }

    fn answer(&self) -> Value {
        json!({"slide": self.index, "count": self.slides.len(), "text": self.slide()})
    }
}

params! {
    pub struct Start {
        /// The slide to start from, counted from 0 (default 0; past the last: the last).
        slide: Option<usize>,
    }
}

/// The keys of a slide being shown.
const NEXT_KEYS: &[Binding] = &[
    Binding::new("Right", "{}"),
    Binding::new("Down", "{}"),
    Binding::new("PageDown", "{}"),
    Binding::new("Space", "{}"),
    Binding::new("Enter", "{}"),
];
const PREVIOUS_KEYS: &[Binding] = &[
    Binding::new("Left", "{}"),
    Binding::new("Up", "{}"),
    Binding::new("PageUp", "{}"),
    Binding::new("Backspace", "{}"),
];
/// Home and End: the first slide and the last (past the last is the last).
const GO_KEYS: &[Binding] = &[Binding::new("Home", r#"{"slide": 0}"#), Binding::new("End", r#"{"slide": 1000000}"#)];
const STOP_KEYS: &[Binding] = &[Binding::new("Escape", "{}")];

fn presenting(s: &Session) -> Option<&'static str> {
    if s.presentation.is_some() { None } else { Some("no note is being presented") }
}

fn a_note_is_open(s: &Session) -> Option<&'static str> {
    if s.tab.canvas.is_some() || s.tab.base.is_some() || s.tab.media.is_some() || s.tab.graph_view.is_some() {
        Some("open a note first")
    } else {
        None
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    let loc = "Tools › Slides";
    vec![
        CommandSpec::new("slides.start", "Start Presentation", loc, start)
            .note("the open note one slide at a time over the whole window, cut at its `---` lines; answers the slide shown, `count` and its `text`")
            .example(r#"{"slide": 0}"#)
            .when(a_note_is_open)
            .keeps_document(),
        CommandSpec::new("slides.next", "Next Slide", loc, next)
            .bindings(NEXT_KEYS)
            .when(presenting)
            .keeps_document(),
        CommandSpec::new("slides.previous", "Previous Slide", loc, previous)
            .bindings(PREVIOUS_KEYS)
            .when(presenting)
            .keeps_document(),
        CommandSpec::new("slides.goTo", "Go to Slide", loc, go_to)
            .bindings(GO_KEYS)
            .example(r#"{"slide": 2}"#)
            .when(presenting)
            .keeps_document(),
        CommandSpec::new("slides.stop", "End Presentation", loc, stop)
            .bindings(STOP_KEYS)
            .when(presenting)
            .keeps_document(),
    ]
}

/// The note's slides: its lines cut at each `---` line outside code, each slide trimmed of
/// the empty lines around it; a note without one is one slide.
pub fn cut(doc: &pyrite_model::Document) -> Vec<String> {
    let mut slides = vec![String::new()];
    let body = doc.blocks.iter().skip(super::anchors::frontmatter_end(doc));
    for block in body {
        let rule = block.kind != pyrite_model::BlockKind::CodeBlock && block.text.trim_end() == "---";
        if rule && slides.len() < MAX_SLIDES {
            slides.push(String::new());
            continue;
        }
        if let Some(slide) = slides.last_mut() {
            slide.push_str(&block.text);
            slide.push('\n');
        }
    }
    slides.iter().map(|s| s.trim_matches('\n').to_string()).collect()
}

fn start(s: &mut Session, v: Start) -> CmdResult {
    let slides = cut(&s.tab.doc);
    let index = v.slide.unwrap_or(0).min(slides.len().saturating_sub(1));
    let shown = Presentation { title: s.tab.doc.title.clone(), slides, index };
    let answer = shown.answer();
    s.presentation = Some(shown);
    Ok(answer)
}

fn shown(s: &mut Session) -> Result<&mut Presentation, CmdError> {
    s.presentation.as_mut().ok_or_else(|| CmdError::Disabled("no note is being presented".into()))
}

fn next(s: &mut Session, _: NoParams) -> CmdResult {
    let p = shown(s)?;
    p.index = p.index.saturating_add(1).min(p.slides.len().saturating_sub(1));
    Ok(p.answer())
}

fn previous(s: &mut Session, _: NoParams) -> CmdResult {
    let p = shown(s)?;
    p.index = p.index.saturating_sub(1);
    Ok(p.answer())
}

fn go_to(s: &mut Session, v: Start) -> CmdResult {
    let p = shown(s)?;
    p.index = v.slide.unwrap_or(0).min(p.slides.len().saturating_sub(1));
    Ok(p.answer())
}

fn stop(s: &mut Session, _: NoParams) -> CmdResult {
    let p = s.presentation.take().ok_or_else(|| CmdError::Disabled("no note is being presented".into()))?;
    Ok(json!({"stopped": p.index}))
}
