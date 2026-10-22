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

use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session};

/// Deepest split path accepted.
const MAX_PATH: usize = 32;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("workspace.resizeSplit", "Resize Split", "View › Panes", resize_split)
            .params(r#"{"split": [n, …] (child indexes from the root to the split; []: the root), "sizes": [n, …] (one positive weight per child; each keeps at least 5 %)}"#)
            .example(r#"{"split": [], "sizes": [2, 1]}"#)
            .when(|s| if s.panes().pane_count() > 1 { None } else { Some("the window has one pane") })
            .pure(),
    ]
}

fn numbers<T>(v: &Value, key: &str, f: impl Fn(&Value) -> Option<T>) -> Result<Vec<T>, CmdError> {
    let list = v
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| CmdError::Params(format!("`{key}` must be a list of numbers")))?;
    if list.len() > crate::panes::MAX_PANES.max(MAX_PATH) {
        return Err(CmdError::Params(format!("`{key}` is too long")));
    }
    list.iter().map(|x| f(x).ok_or_else(|| CmdError::Params(format!("`{key}` must be a list of numbers")))).collect()
}

fn resize_split(s: &mut Session, v: &Value) -> CmdResult {
    let path = numbers(v, "split", |x| x.as_u64().and_then(|n| usize::try_from(n).ok()))?;
    let sizes = numbers(v, "sizes", Value::as_f64)?;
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
