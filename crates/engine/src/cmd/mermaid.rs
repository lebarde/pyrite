//! Mermaid diagrams as commands: `diagram.insert` starts one from a small example of its type,
//! so that nobody has to know the syntax first; `document.exportMermaid` lays out the note's
//! ```` ```mermaid ```` fences (or a source given) and returns them as SVG in the theme's
//! colours, or writes one to a file.

use std::path::PathBuf;

use pyrite_model::Pos;
use serde_json::{Value, json};

use crate::params::FilePath;
use crate::{CmdError, CmdResult, CommandSpec, Session, io, mermaid, params};

params! {
    pub struct Export {
        /// A block of the diagram (default: every diagram of the note).
        block: Option<usize>,
        /// Draw this instead.
        source: Option<String>,
        /// Write the SVG of the one diagram there; relative: in the vault.
        path: Option<FilePath>,
        /// Also its shapes, lines and texts.
        geometry: Option<bool>,
    }
}

crate::choice! {
    /// The types of diagram `diagram.insert` starts.
    pub enum DiagramKind {
        Flowchart = "flowchart",
        Sequence = "sequence",
        State = "state",
        Class = "class",
        /// Entity-relationship.
        Er = "er",
        Gantt = "gantt",
        Pie = "pie",
    }
}

params! {
    pub struct Insert {
        /// The type of diagram.
        kind: DiagramKind,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("diagram.insert", "Insert Diagram", "Editor", insert)
            .note("a small example of the type, after the caret's line (or the code block it is in), the caret in it")
            .example(r#"{"kind": "flowchart"}"#),
        CommandSpec::new("document.exportMermaid", "Export Mermaid Diagrams", "Agents", export)
            .example(r#"{"source": "graph LR\nA-->B"}"#),
    ]
}

/// A small diagram of a type: it shows the syntax worth knowing, to be changed rather than
/// read. In English, like the rest of what commands write into a note (`table.insert`'s
/// `Column 1`): every catalog would need each diagram, as one valid Mermaid text.
fn example(kind: DiagramKind) -> &'static str {
    match kind {
        DiagramKind::Flowchart => "flowchart TD\n    A[Start] --> B{Ready?}\n    B -->|Yes| C[Done]\n    B -->|No| A",
        DiagramKind::Sequence => "sequenceDiagram\n    Alice->>Bob: Hello\n    Bob-->>Alice: Hi",
        DiagramKind::State => {
            "stateDiagram-v2\n    [*] --> Idle\n    Idle --> Busy: start\n    Busy --> Idle: stop\n    Busy --> [*]"
        }
        DiagramKind::Class => {
            "classDiagram\n    class Animal {\n        +String name\n        +eat()\n    }\n    Animal <|-- Dog"
        }
        DiagramKind::Er => "erDiagram\n    CUSTOMER ||--o{ ORDER : places\n    ORDER ||--|{ ITEM : contains",
        DiagramKind::Gantt => {
            "gantt\n    title Project\n    dateFormat YYYY-MM-DD\n    section First phase\n    Design :a, 2026-01-05, 5d\n    Build :after a, 10d"
        }
        DiagramKind::Pie => "pie title Time spent\n    \"Work\" : 60\n    \"Rest\" : 40",
    }
}

fn insert(s: &mut Session, v: Insert) -> CmdResult {
    let caret = s.tab.sel.focus.block;
    // A fence can't hold another one: the diagram goes after the code block the caret is in.
    let line = s
        .tab
        .doc
        .fences()
        .into_iter()
        .find(|f| f.lines.contains(&caret))
        .map_or(caret, |f| f.lines.end.saturating_sub(1));
    let len = s.tab.doc.block(line).map_or(0, |b| b.text.len());
    let example = example(v.kind);
    // On a line of its own: the caret's line if it is empty.
    let start = if len > 0 { "\n" } else { "" };
    s.tab.doc.insert_text(Pos::new(line, len), &format!("{start}```mermaid\n{example}\n```"))?;
    let open = if len > 0 { line.saturating_add(1) } else { line };
    let last = open.saturating_add(example.lines().count());
    // The caret on the example's last line: the source shows, the diagram under it.
    let end = s.tab.doc.block(last).map_or(0, |b| b.text.len());
    s.tab.sel = crate::Selection { anchor: Pos::new(last, end), focus: Pos::new(last, end) };
    Ok(json!({"blocks": [open, last.saturating_add(2)]}))
}

fn export(s: &mut Session, v: Export) -> CmdResult {
    let theme = std::sync::Arc::clone(s.appearance.theme());
    let look = mermaid::look(&theme);
    let with_geometry = v.geometry == Some(true);
    let mut found: Vec<(Option<(usize, usize)>, String)> = Vec::new();
    if let Some(src) = v.source.as_deref() {
        if src.len() > pyrite_render::mermaid::MAX_SOURCE_BYTES {
            return Err(CmdError::Params("`source` is too large".into()));
        }
        found.push((None, src.to_string()));
    } else {
        let block = v.block;
        if let Some(b) = block
            && b >= s.tab.doc.blocks.len()
        {
            return Err(CmdError::Params(format!("no block {b} (the document has {})", s.tab.doc.blocks.len())));
        }
        for f in pyrite_render::mermaid::fences(&s.tab.doc).into_iter().take(mermaid::MAX_DIAGRAMS) {
            if block.is_none_or(|b| f.blocks.contains(&b)) {
                found.push((Some((f.blocks.start, f.blocks.end)), f.source(&s.tab.doc)));
            }
        }
        if block.is_some() && found.is_empty() {
            return Err(CmdError::Params("that block is not in a Mermaid diagram".into()));
        }
    }
    let mut out = Vec::with_capacity(found.len());
    let mut svgs = Vec::with_capacity(found.len());
    for (blocks, src) in &found {
        let mut d = serde_json::Map::new();
        if let Some((a, b)) = blocks {
            d.insert("blocks".into(), json!([a, b]));
        }
        match pyrite_render::mermaid::parse(src).and_then(|g| mermaid::layout(&theme, &g).map(|geo| (g.kind(), geo))) {
            Ok((kind, geo)) => {
                let svg = pyrite_render::mermaid::svg(&geo, &look);
                d.insert("kind".into(), json!(kind));
                d.insert("width".into(), json!(geo.width));
                d.insert("height".into(), json!(geo.height));
                d.insert("svg".into(), json!(svg));
                if with_geometry {
                    d.insert("geometry".into(), serde_json::to_value(&geo).unwrap_or(Value::Null));
                }
                svgs.push(Some(svg));
            }
            Err(e) => {
                d.insert("error".into(), json!({"line": e.line, "message": e.message}));
                svgs.push(None);
            }
        }
        out.push(Value::Object(d));
    }
    let Some(path) = v.path.as_deref() else { return Ok(json!({"diagrams": out})) };
    if path.trim().is_empty() {
        return Err(CmdError::Params("`path` is empty".into()));
    }
    let svg = match svgs.as_slice() {
        [Some(svg)] => svg,
        [None] => {
            let why = out
                .first()
                .and_then(|d| d.pointer("/error/message"))
                .and_then(Value::as_str)
                .unwrap_or("it can't be drawn");
            return Err(CmdError::Failed(format!("the diagram can't be drawn: {why}")));
        }
        [] => return Err(CmdError::Params("the note has no Mermaid diagram".into())),
        _ => return Err(CmdError::Params("the note has several diagrams: give `block` to pick one".into())),
    };
    let mut dest = PathBuf::from(path);
    if dest.is_relative() {
        let root =
            s.vault_root.clone().ok_or_else(|| CmdError::Params("a relative `path` needs an open vault".into()))?;
        if io::vault_relative(&root, &root.join(&dest)).is_none() {
            return Err(CmdError::Params("`path` must stay inside the vault".into()));
        }
        dest = root.join(dest);
    }
    let written = io::write_text(&s.access, &dest, svg)?;
    s.files_version = s.files_version.wrapping_add(1);
    Ok(json!({"diagrams": out, "path": written.display().to_string()}))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{DiagramKind, example};
    use crate::{Selection, Session, mermaid};

    const KINDS: [(DiagramKind, &str); 7] = [
        (DiagramKind::Flowchart, "flowchart"),
        (DiagramKind::Sequence, "sequenceDiagram"),
        (DiagramKind::State, "stateDiagram"),
        (DiagramKind::Class, "classDiagram"),
        (DiagramKind::Er, "erDiagram"),
        (DiagramKind::Gantt, "gantt"),
        (DiagramKind::Pie, "pie"),
    ];

    /// A diagram starts from an example of its type: on an empty line, after a line of text,
    /// after the code block the caret is in; the caret ends up in it.
    #[test]
    fn a_diagram_is_inserted_from_an_example() {
        let mut s = Session::new(crate::model::Document::from_text("").unwrap());
        let r = s.run("diagram.insert", &json!({"kind": "sequence"})).unwrap();
        assert_eq!(r["blocks"], json!([0, 5]));
        assert_eq!(
            s.tab.doc.plain_text(),
            "```mermaid\nsequenceDiagram\n    Alice->>Bob: Hello\n    Bob-->>Alice: Hi\n```"
        );
        assert_eq!(s.tab.sel.focus.block, 3, "on the last line of the example");
        assert_eq!(s.tab.sel.focus.off, "    Bob-->>Alice: Hi".len());
        // The caret is still in that fence: the next one goes after it, not inside.
        s.run("diagram.insert", &json!({"kind": "pie"})).unwrap();
        assert_eq!(mermaid::diagrams(&Default::default(), &s.tab.doc).len(), 2);
        assert!(mermaid::diagrams(&Default::default(), &s.tab.doc).iter().all(|(_, g)| g.is_ok()));

        let mut s = Session::new(crate::model::Document::from_text("text\nnext").unwrap());
        let r = s.run("diagram.insert", &json!({"kind": "state"})).unwrap();
        assert_eq!(r["blocks"], json!([1, 8]), "on the next line");
        assert!(s.tab.doc.plain_text().starts_with("text\n```mermaid\nstateDiagram-v2\n"));
        assert!(s.tab.doc.plain_text().ends_with("\n```\nnext"), "{}", s.tab.doc.plain_text());
        assert!(s.run("diagram.insert", &json!({"kind": "nope"})).is_err());
        assert_eq!(s.tab.sel, {
            let p = pyrite_model::Pos::new(6, "    Busy --> [*]".len());
            Selection { anchor: p, focus: p }
        });
    }

    /// Every example is a diagram that can be drawn: it is the first one the user sees.
    #[test]
    fn every_example_can_be_drawn() {
        for (kind, name) in KINDS {
            let src = example(kind);
            assert!(mermaid::render(&Default::default(), src).is_ok(), "{name}: {src}");
            assert_eq!(pyrite_render::mermaid::parse(src).unwrap().kind(), name);
        }
    }

    /// Agents get a note's diagrams as SVG, an error with its line for a broken one, and can
    /// draw a source of their own.
    #[test]
    fn agents_export_diagrams() {
        let mut s = Session::new(crate::model::Document::default());
        s.run(
            "document.setText",
            &json!({"text": "# T\n```mermaid\ngraph LR\nA-->B\n```\n```mermaid\ngraph LR\nA[oops\n```"}),
        )
        .unwrap();
        let r = s.run("document.exportMermaid", &json!({})).unwrap();
        let d = r["diagrams"].as_array().unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[0]["blocks"], json!([1, 5]));
        assert_eq!(d[0]["kind"], "flowchart");
        assert!(d[0]["svg"].as_str().unwrap().starts_with("<svg"));
        assert_eq!(d[1]["error"]["line"], 2);
        let one = s.run("document.exportMermaid", &json!({"block": 3})).unwrap();
        assert_eq!(one["diagrams"].as_array().unwrap().len(), 1);
        assert!(s.run("document.exportMermaid", &json!({"block": 0})).is_err());
        assert!(s.run("document.exportMermaid", &json!({"block": 99})).is_err());
        let src = s.run("document.exportMermaid", &json!({"source": "pie\n\"a\": 1", "geometry": true})).unwrap();
        assert_eq!(src["diagrams"][0]["kind"], "pie");
        assert!(src["diagrams"][0]["geometry"]["items"].is_array());
        assert!(s.run("document.exportMermaid", &json!({"path": "x.svg"})).is_err(), "two diagrams, no vault");
    }
}
