//! Mermaid diagrams without the app: `document.exportMermaid` lays out the note's
//! ```` ```mermaid ```` fences (or a source given) and returns them as SVG in the theme's
//! colours, or writes one to a file.

use std::path::PathBuf;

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

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("document.exportMermaid", "Export Mermaid Diagrams", "Agents", export)
            .example(r#"{"source": "graph LR\nA-->B"}"#),
    ]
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

    use crate::Session;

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
