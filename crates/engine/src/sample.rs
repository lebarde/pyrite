//! The sample document: original text written for Pyrite (never copied from the reference
//! application's templates or samples). Used by `--sample`, the tests and the screenshots.

use pyrite_model::Document;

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
