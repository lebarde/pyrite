//! The canvases that point to a note (Obsidian 1.12's backlinks from canvases): a note card
//! showing it, or a text card linking to it. The boards' references are kept with each file's
//! stamp: the list of boards is looked at again when the vault's files change
//! ([`crate::Session::files_version`]), a board read again only when its file did.

use std::collections::BTreeMap;

use pyrite_model::VaultPath;

use super::Canvas;
use crate::io::{self, FileStamp};
use crate::{CmdError, Session};

/// Most canvases looked at in one vault.
pub const MAX_BOARDS: usize = 10_000;

/// What one board points to.
#[derive(Clone, Debug, Default)]
struct Board {
    stamp: Option<FileStamp>,
    /// `(card id, the file a note card shows)`.
    files: Vec<(String, String)>,
    /// `(card id, a link's target as written)`: wikilinks, then Markdown links, of text cards.
    links: Vec<(String, String)>,
}

impl Board {
    fn read(canvas: &Canvas, stamp: Option<FileStamp>) -> Board {
        let mut board = Board { stamp, ..Board::default() };
        for card in &canvas.nodes {
            if let Some(file) = card.file.as_deref().filter(|_| card.kind == "file") {
                board.files.push((card.id.clone(), file.to_string()));
            }
            if let Some(text) = card.text.as_deref().filter(|_| card.kind == "text") {
                let wiki = pyrite_formats::wikilink_spans(text).into_iter().map(|(_, l)| l.target);
                let markdown = pyrite_formats::markdown_link_spans(text).into_iter().map(|l| l.path);
                board.links.extend(wiki.chain(markdown).map(|t| (card.id.clone(), t)));
            }
        }
        board
    }
}

/// The vault's boards and what they point to.
#[derive(Clone, Debug, Default)]
pub struct CanvasLinks {
    /// The [`Session::files_version`] the list of boards was made at.
    listed_at: Option<(std::path::PathBuf, u64)>,
    boards: BTreeMap<VaultPath, Board>,
}

/// The canvases of the vault whose cards point to `target`, each with those cards' ids, in
/// the vault's order.
pub fn linking(s: &mut Session, target: &VaultPath) -> Result<Vec<(VaultPath, Vec<String>)>, CmdError> {
    refresh(s)?;
    let graph = &s.graph;
    let found = s.canvas_links.boards.iter().filter_map(|(path, board)| {
        let shows = board.files.iter().filter(|(_, f)| f.trim_start_matches('/') == target.as_str());
        let links = board.links.iter().filter(|(_, l)| {
            graph.resolve(l) == Some(target) || graph.resolve(&graph.markdown_target(path, l).0) == Some(target)
        });
        let mut cards: Vec<String> = shows.chain(links).map(|(id, _)| id.clone()).collect();
        cards.dedup();
        (!cards.is_empty()).then(|| (path.clone(), cards))
    });
    Ok(found.collect())
}

/// Bring the boards up to date: listed again when the vault's files changed, each read again
/// when its file did.
fn refresh(s: &mut Session) -> Result<(), CmdError> {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let now = (root.clone(), s.files_version);
    if s.canvas_links.listed_at.as_ref() != Some(&now) {
        let tree = io::scan_vault(&s.access, &root)?;
        let listed: Vec<VaultPath> = tree
            .notes()
            .filter(|p| crate::cmd::canvas::is_canvas(std::path::Path::new(p.as_str())))
            .take(MAX_BOARDS)
            .cloned()
            .collect();
        let old = std::mem::take(&mut s.canvas_links.boards);
        s.canvas_links.boards =
            listed.into_iter().map(|p| (p.clone(), old.get(&p).cloned().unwrap_or_default())).collect();
        s.canvas_links.listed_at = Some(now);
    }
    let access = &s.access;
    for (path, board) in &mut s.canvas_links.boards {
        let file = root.join(path.as_str());
        let stamp = io::stamp(access, &file);
        if stamp.is_some() && stamp == board.stamp {
            continue;
        }
        // A board that can't be read points to nothing (it may be half written).
        let canvas = io::read_text(access, &file, super::MAX_BYTES).ok().and_then(|t| Canvas::parse(&t).ok());
        *board = canvas.map(|c| Board::read(&c, stamp)).unwrap_or_default();
    }
    Ok(())
}
