//! The sample document: original text written for Pyrite (never copied from the reference
//! application's templates or samples). Used by `--sample`, the tests and the screenshots.

use pyrite_model::Document;

/// A note with a little of everything, the one every command's example runs on: in the tests, and with
/// `--sample`.
pub fn sample_document() -> Document {
    let text = "# The Pyrite Handbook\n\
                Pyrite is built one command at a time.\n\
                Every action has an id, and every id can be run by a person, a script or an agent.\n\
                ## Getting started\n\
                Type anywhere, undo anything, and save without fear: a failed save never touches your file.";
    let mut d = Document::from_text(text).unwrap_or_default();
    d.title = "The Pyrite Handbook".into();
    d.frontmatter.insert("status".into(), "draft".into());
    d
}

/// The sandbox vault's notes (`vault.openSandbox`): a place to try Pyrite without touching a
/// vault of one's own. Original text written for Pyrite, as `(path in the vault, text)`; no
/// note starts with its own name as a heading: the inline title shows it.
pub const SANDBOX: &[(&str, &str)] = &[
    (
        "Start here.md",
        "---\ntags: [sandbox]\n---\nThis vault is a sandbox: change, move or delete anything, nothing here is yours to lose. Its notes are written again when they are missing the next time it opens.\n\n- [[Writing]]: Markdown as you type it.\n- [[Linking]]: notes that point to each other.\n- [[Tasks]]: lists you tick.\n- [[Ideas/A garden of notes]]: a note in a folder.\n\nPress the command palette's key and type a few letters of what you want to do: every action of Pyrite is a command.\n",
    ),
    (
        "Writing.md",
        "Text can be **bold**, *italic*, ~~struck~~, ==highlighted== or `code`.\n\n## Lists\n\n- a point\n  - a point inside it\n1. first\n2. second\n\n## A quote and a callout\n\n> A note is a thought you can find again.\n\n> [!tip] Try it\n> Put the caret on a line: its Markdown shows; move away and it hides.\n\n## A table\n\n| Fruit | Colour |\n| --- | --- |\n| Lemon | yellow |\n| Plum | purple |\n\n## Code\n\n```rust\nfn main() {\n    println!(\"hello\");\n}\n```\n",
    ),
    (
        "Linking.md",
        "---\naliases: [Links]\n---\nTwo square brackets make a link: [[Writing]]. A link to a heading: [[Writing#Lists]]. A link with other words: [[Tasks|the to-do list]].\n\nA link to a note that doesn't exist yet, like [[Someday]], creates it when you follow it.\n\nThe notes that link here show in the backlinks panel; the graph view draws them all. #sandbox\n",
    ),
    (
        "Tasks.md",
        "- [x] Open the sandbox\n- [ ] Tick this box\n- [ ] Write a new note and link it from [[Start here]]\n- [ ] Open the graph view\n",
    ),
    (
        "A presentation.md",
        "# A presentation\n\nEach `---` line starts a new slide: run Start Presentation from the command palette.\n\n---\n\n## Second slide\n\n- The arrows go from one slide to the next\n- Escape ends the presentation\n\n---\n\n## The end\n\nThank you!\n",
    ),
    (
        "Ideas/A garden of notes.md",
        "---\nstatus: growing\n---\nNotes grow better linked than filed. This one lives in the folder Ideas, and still links back to [[Start here]].\n",
    ),
];

/// The folder of a phone app's own vault, and its first note.
pub const FIRST_VAULT: &str = "Pyrite";
/// Its first note.
pub const FIRST_NOTE: &str = "Welcome.md";

impl crate::Session {
    /// Open the app's own vault in `folder` (a phone's, where no vault was opened yet), made with
    /// a first note when it isn't there. What went wrong is in the status bar.
    pub fn open_first_vault(&mut self, folder: &std::path::Path) {
        let vault = match first_vault(folder) {
            Ok(vault) => vault,
            Err(e) => {
                self.status = e;
                return;
            }
        };
        // No vault opened before (the first launch): nothing went wrong, whatever opening the
        // last one said.
        self.status.clear();
        if let Err(e) = self.run("vault.open", &serde_json::json!({"path": vault})) {
            self.status = e.to_string();
        }
        if self.tab_is_empty() {
            let _ = self.run("file.open", &serde_json::json!({"path": FIRST_NOTE}));
        }
    }
}

fn first_vault(folder: &std::path::Path) -> Result<std::path::PathBuf, String> {
    let vault = folder.join(FIRST_VAULT);
    let access = crate::FileAccess::Unrestricted;
    crate::io::ensure_folder(&access, &vault).map_err(|e| e.to_string())?;
    let note = vault.join(FIRST_NOTE);
    if !crate::io::exists(&access, &note) {
        crate::io::atomic_write(&note, sample_document().plain_text().as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(vault)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A phone's first launch: the vault is made with its note, open; the next one changes
    /// nothing in it.
    #[test]
    fn a_first_vault_is_made_once() {
        let folder = std::env::temp_dir().join(format!("pyrite-first-vault-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let note = folder.join(FIRST_VAULT).join(FIRST_NOTE);
        for text in ["", "mine"] {
            if !text.is_empty() {
                std::fs::write(&note, text).unwrap();
            }
            let mut s = crate::Session::new(Document::new());
            s.status = "no vault to open".into();
            s.open_first_vault(&folder);
            assert_eq!(s.status, "");
            assert_eq!(s.tab.path.as_deref(), Some(crate::fsys::canonicalize(&note).unwrap().as_path()));
            assert!(text.is_empty() || s.tab.doc.plain_text() == text);
        }
        let _ = std::fs::remove_dir_all(&folder);
    }
}
