//! What Pyrite says about itself: the information a bug report needs.

use serde_json::{Value, json};

use crate::params::NoParams;
use crate::shows::Shows;
use crate::{CmdResult, CommandSpec, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("app.debugInfo", "Debug Information", "Help", debug_info)
            .note("the version, the system, the language, the theme and the vault's size, as text copied to the clipboard for a bug report; no note's name or content")
            .shows(Shows::Clipboard)
            .keeps_document(),
    ]
}

fn debug_info(s: &mut Session, _: NoParams) -> CmdResult {
    let a = &s.appearance;
    let info = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "system": format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        "language": s.shown_language().code(),
        "theme": a.current_theme().map_or("default", |t| t.name.as_str()),
        "scheme": a.scheme().name(),
        "snippets": a.snippets.len(),
        "fontSize": a.settings.font_size,
        "zoom": a.zoom,
        "keymap": s.options.keymap,
        "vault": s.vault_root.is_some(),
        "notes": s.graph.notes().count(),
        "tabs": s.tab_count(),
    });
    Ok(json!({"info": info, "text": text(&info)}))
}

/// One `key: value` line each, as Obsidian's dialog copies them.
fn text(info: &Value) -> String {
    let mut out = String::from("Pyrite\n");
    for (k, v) in info.as_object().into_iter().flatten() {
        let v = match v {
            Value::String(s) => s.clone(),
            Value::Null => "none".into(),
            v => v.to_string(),
        };
        out.push_str(&format!("{k}: {v}\n"));
    }
    out
}
