//! The panes' sizes.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

use serde_json::json;

use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct Resize {
        /// Child indexes from the root to the split; []: the root.
        split: Vec<usize>,
        /// One positive weight per child; each keeps at least 5 %.
        sizes: Vec<f64>,
    }
}

/// Deepest split path accepted.
const MAX_PATH: usize = 32;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("workspace.resizeSplit", "Resize Split", "View › Panes", resize_split)
            .example(r#"{"split": [], "sizes": [2, 1]}"#)
            .when(|s| if s.panes().pane_count() > 1 { None } else { Some("the window has one pane") })
            .pure(),
    ]
}

fn resize_split(s: &mut Session, v: Resize) -> CmdResult {
    let longest = crate::panes::MAX_PANES.max(MAX_PATH);
    for (key, n) in [("split", v.split.len()), ("sizes", v.sizes.len())] {
        if n > longest {
            return Err(CmdError::Params(format!("`{key}` is too long")));
        }
    }
    let (path, sizes) = (v.split, v.sizes);
    if !s.resize_split(&path, &sizes) {
        return Err(CmdError::Params(
            "no split there, or not one positive size per pane (see `workspace.panes`)".into(),
        ));
    }
    Ok(json!({"panes": s.panes()}))
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use pyrite_model::Document;
    use serde_json::json;

    #[test]
    fn splits_are_resized() {
        let mut s = Session::new(Document::new());
        assert!(s.run("workspace.resizeSplit", &json!({"split": [], "sizes": [1]})).is_err(), "one pane");
        s.run("workspace.splitVertical", &json!({})).unwrap();
        s.run("workspace.splitHorizontal", &json!({})).unwrap();
        let r = s.run("workspace.resizeSplit", &json!({"split": [], "sizes": [3, 1]})).unwrap();
        assert_eq!(r["panes"]["root"]["sizes"], json!([750, 250]));
        s.run("workspace.resizeSplit", &json!({"split": [1], "sizes": [1, 1000]})).unwrap();
        assert_eq!(s.panes().root.shares().len(), 2);
        let inner = &s.run("workspace.resizeSplit", &json!({"split": [1], "sizes": [1, 1000]})).unwrap()["panes"]["root"]
            ["children"][1];
        assert_eq!(inner["sizes"], json!([50, 999]), "at least 5 %");
        for bad in [
            json!({"split": [0], "sizes": [1, 1]}),
            json!({"split": [], "sizes": [1, -1]}),
            json!({"split": [], "sizes": [1]}),
            json!({"split": [9, 9], "sizes": [1, 1]}),
            json!({"split": "x", "sizes": []}),
        ] {
            assert!(s.run("workspace.resizeSplit", &bad).is_err(), "{bad}");
        }
        // Splitting inside keeps the outer sizes.
        s.run("workspace.splitVertical", &json!({})).unwrap();
        assert_eq!(serde_json::to_value(s.panes()).unwrap()["root"]["sizes"], json!([750, 250]));
    }
}
