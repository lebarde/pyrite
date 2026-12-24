//! What the modules draw. The window asks for a [`Drawing`]: everything it takes to draw a thing,
//! that belongs to no session, so the window may have it drawn on another thread and never wait
//! for a query that goes through twenty thousand notes. An agent asks with `plugins.draw`, and
//! reads the same tree.

use std::sync::Arc;

use pyrite_extend::{Fence, Mark, Sight, Widget};

use super::Loaded;
use crate::Session;

/// What a module is asked to draw.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subject {
    /// A code block: its first line's words after the fence, its lines.
    #[allow(missing_docs)]
    Block { info: String, source: String },
    /// The open note, which has a view of its own: its text.
    #[allow(missing_docs)]
    Note { text: Arc<str> },
    /// A view of a side panel, by its command's id.
    #[allow(missing_docs)]
    View { id: String },
}

/// Something to draw, by whom, from what.
pub struct Drawing {
    loaded: Arc<Loaded>,
    subject: Subject,
    sight: Sight,
    /// The vault wasn't read yet: what is drawn will be drawn again once it is.
    pub waiting: bool,
}

/// A code block's language, in small letters, and what follows it on its first line.
pub fn language_of(info: &str) -> (String, &str) {
    let info = info.trim();
    let (word, rest) = info.split_once(char::is_whitespace).unwrap_or((info, ""));
    (word.trim_matches(['{', '}', '.']).to_lowercase(), rest.trim())
}

impl Drawing {
    /// Draw it. A module that fails, or panics, draws why.
    pub fn draw(&self) -> Widget {
        let module = &self.loaded.module;
        let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &self.subject {
            Subject::Block { info, source } => {
                let (language, info) = language_of(info);
                module.block(&Fence { language: &language, info, source }, &self.sight)
            }
            Subject::Note { text } => module.note(text, &self.sight),
            Subject::View { id } => module.view(pyrite_extend::split_id(id).map_or("", |(_, name)| name), &self.sight),
        }));
        match drawn {
            Ok(Ok(widget)) => widget.bounded(),
            Ok(Err(e)) => Widget::error(e.0),
            Err(_) => Widget::error(format!("internal error in {}", self.loaded.about.id)),
        }
    }

    /// Whether it needs the vault, which may be long to go through: worth another thread.
    pub fn is_long(&self) -> bool {
        /// Under this many notes, drawing takes less than starting a thread and drawing twice.
        const FEW: usize = 500;
        self.sight.vault.notes().len() > FEW && !matches!(self.subject, Subject::Note { .. })
    }
}

impl Session {
    /// The module that draws the code blocks of `info`'s language, if one that is on does.
    pub fn draws_block(&self, info: &str) -> bool {
        !self.plugins.on.is_empty() && self.drawer(info).is_some()
    }

    fn drawer(&self, info: &str) -> Option<&Arc<Loaded>> {
        let (language, _) = language_of(info);
        self.plugins.on.iter().find(|l| !language.is_empty() && l.draws(&language))
    }

    /// The property that gives the open note a view of its own, if a module that is on has one.
    pub fn note_view(&self) -> Option<&str> {
        let has = |p: &&String| self.tab.doc.frontmatter.contains_key(*p);
        self.plugins.on.iter().find_map(|l| l.contributes.notes.iter().find(has)).map(String::as_str)
    }

    /// What it takes to draw `subject` for the note `note` (its path in the vault). `None`: no
    /// module that is on draws it.
    pub fn drawing(&self, subject: Subject, note: Option<Arc<str>>) -> Option<Drawing> {
        let loaded = match &subject {
            Subject::Block { info, .. } => self.drawer(info)?,
            Subject::Note { .. } => {
                let property = self.note_view()?;
                self.plugins.on.iter().find(|l| l.contributes.notes.iter().any(|p| p == property))?
            }
            Subject::View { id } => {
                let (module, name) = pyrite_extend::split_id(id)?;
                self.plugins.get(module).filter(|l| l.contributes.views.iter().any(|v| v.name == name))?
            }
        };
        let index = &self.plugins.index;
        let sight = self.sight(loaded, note, index.vault());
        Some(Drawing {
            loaded: Arc::clone(loaded),
            subject,
            sight,
            waiting: self.vault_root.is_some() && !index.is_ready(),
        })
    }

    /// What tells one drawing of the same subject from the next: the vault read, the modules and
    /// their settings, the theme when a module reads its sheets, the day.
    pub fn drawn_from(&self) -> (u64, u64, i64) {
        let day = crate::bases::value::now_ms().div_euclid(crate::bases::value::MS_DAY);
        let sheets = self.plugins.styled.map_or(0, |(theme, _)| theme);
        (self.plugins.index.version(), self.plugins.version.wrapping_add(sheets), day)
    }

    /// How the modules dress a line of the note `note`, by its text: in order, none over another.
    /// The first module that asked for something the line holds dresses it.
    pub fn marks(&self, line: &str, note: Option<&Arc<str>>) -> Vec<Mark> {
        let wants = |l: &&Arc<Loaded>| l.contributes.dresses.iter().any(|d| line.contains(d.as_str()));
        let mut all: Vec<Mark> = Vec::new();
        for l in self.plugins.on.iter().filter(wants) {
            // A line that asks something of the vault has it read.
            let vault = if l.contributes.asks_in_lines.iter().any(|d| line.contains(d.as_str())) {
                self.plugins.index.vault()
            } else {
                Arc::default()
            };
            let sight = self.sight(l, note.cloned(), vault);
            all.extend(l.module.marks(line, &sight).into_iter().filter(|m| line.get(m.range.clone()).is_some()));
        }
        all.sort_by_key(|m| (m.range.start, m.range.end));
        let mut end = 0;
        all.retain(|m| {
            let free = m.range.start >= end && !m.range.is_empty();
            if free {
                end = m.range.end;
            }
            free
        });
        all
    }

    /// The icon a module gives a file or a folder, by its path in the vault: one of Pyrite's by name,
    /// or an emoji. A name Pyrite has no icon for (another application's) gives none.
    pub fn file_icon(&self, path: &str) -> Option<String> {
        let shows = |icon: &String| crate::icons::path(icon).is_some() || !icon.is_ascii();
        self.plugins.on.iter().filter(|l| l.contributes.icons).find_map(|l| {
            let sight = self.sight(l, None, self.plugins.index.vault());
            l.module.icon(path, &sight).filter(shows)
        })
    }

    /// Whether a module that is on gives icons.
    pub fn gives_icons(&self) -> bool {
        self.plugins.on.iter().any(|l| l.contributes.icons)
    }

    /// Whether a module that is on dresses lines at all.
    pub fn dresses_lines(&self) -> bool {
        self.plugins.on.iter().any(|l| !l.contributes.dresses.is_empty())
    }
}
