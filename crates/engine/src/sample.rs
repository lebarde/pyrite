//! The sample document: original text written for Pyrite (never copied from the reference
//! application's templates or samples). Used by `--sample`, the tests and the screenshots.

use pyrite_model::{BlockKind, Document};

pub fn sample_document() -> Document {
    let text = "The Pyrite Handbook\n\
                Pyrite is built one command at a time.\n\
                Every action has an id, and every id can be run by a person, a script or an agent.\n\
                Getting started\n\
                Type anywhere, undo anything, and save without fear: a failed save never touches your file.";
    let mut d = Document::from_text(text).unwrap_or_default();
    d.title = "The Pyrite Handbook".into();
    let _ =
        d.update_blocks(pyrite_model::Pos::new(0, 0), pyrite_model::Pos::new(0, 0), |b| b.kind = BlockKind::Heading1);
    let _ =
        d.update_blocks(pyrite_model::Pos::new(3, 0), pyrite_model::Pos::new(3, 0), |b| b.kind = BlockKind::Heading2);
    d.frontmatter.insert("status".into(), "draft".into());
    d
}
