//! Workspace and UI layout commands.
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

use crate::{CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("workspace.commandPalette", "Open Command Palette", "View › Command Palette", command_palette)
            .key("Mod+Shift+P")
            .params(r#"{"query"?: string}"#)
            .example(r#"{"query": ""}"#)
            .pure(),
        CommandSpec::new("workspace.toggleLeftSidebar", "Toggle Left Sidebar", "View › Sidebars", toggle_left)
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("workspace.toggleRightSidebar", "Toggle Right Sidebar", "View › Sidebars", toggle_right)
            .params(r#"{"value"?: bool}"#)
            .pure(),
    ]
}

fn command_palette(s: &mut Session, v: &Value) -> CmdResult {
    let q = p::str(v, "query").unwrap_or("").trim().to_lowercase();
    let commands: Vec<Value> = s
        .registry()
        .all()
        .iter()
        .filter(|spec| {
            if q.is_empty() {
                true
            } else {
                spec.label.to_lowercase().contains(&q) || spec.id.to_lowercase().contains(&q)
            }
        })
        .map(|spec| {
            json!({
                "id": spec.id,
                "label": spec.label,
                "location": spec.location,
                "shortcut": spec.shortcut,
                "enabled": (spec.enabled)(s).is_none(),
            })
        })
        .collect();

    Ok(json!({
        "query": q,
        "count": commands.len(),
        "commands": commands,
    }))
}

fn toggle_left(s: &mut Session, v: &Value) -> CmdResult {
    s.workspace.left_sidebar = p::bool(v, "value").unwrap_or(!s.workspace.left_sidebar);
    Ok(json!({"workspace": s.workspace}))
}

fn toggle_right(s: &mut Session, v: &Value) -> CmdResult {
    s.workspace.right_sidebar = p::bool(v, "value").unwrap_or(!s.workspace.right_sidebar);
    Ok(json!({"workspace": s.workspace}))
}
