//! Tools: word count, macro recording and playback. A macro is a list of (command, params):
//! the same thing an agent sends, so recorded macros double as scripts.

use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session};

/// Steps a macro may contain.
const MAX_MACRO_STEPS: usize = 10_000;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("tools.wordCount", "Word Count", "Review › Proofing", word_count).pure(),
        CommandSpec::new("tools.recordMacro", "Record Macro", "View › Macros", record)
            .params(r#"{"action": "start" | "stop"}"#)
            .example(r#"{"action": "start"}"#)
            .pure(),
        CommandSpec::new("tools.playMacro", "Play Macro", "View › Macros", play)
            .params(r#"{"steps": [{"command": id, "params"?: object}]}"#)
            .example(
                r#"{"steps": [{"command": "caret.docEnd"}, {"command": "text.insert", "params": {"text": "!"}}]}"#,
            ),
    ]
}

fn word_count(s: &mut Session, _: &Value) -> CmdResult {
    Ok(json!({"words": s.doc.word_count(), "characters": s.doc.plain_text().chars().count()}))
}

fn record(s: &mut Session, v: &Value) -> CmdResult {
    match v.get("action").and_then(Value::as_str) {
        Some("start") => {
            s.recording = Some(Vec::new());
            Ok(json!({"recording": true}))
        }
        Some("stop") => {
            let steps = s.recording.take().ok_or_else(|| CmdError::Disabled("not recording".into()))?;
            let steps: Vec<Value> = steps.into_iter().map(|(c, p)| json!({"command": c, "params": p})).collect();
            Ok(json!({"steps": steps}))
        }
        _ => Err(CmdError::Params("`action` is \"start\" or \"stop\"".into())),
    }
}

/// All steps or none: the first failing step fails the macro and `Session::run` rolls back.
fn play(s: &mut Session, v: &Value) -> CmdResult {
    let steps = v
        .get("steps")
        .and_then(Value::as_array)
        .ok_or_else(|| CmdError::Params("`steps` (array) is required".into()))?;
    if steps.len() > MAX_MACRO_STEPS {
        return Err(CmdError::Params(format!("at most {MAX_MACRO_STEPS} steps")));
    }
    for (i, step) in steps.iter().enumerate() {
        let id = step
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| CmdError::Params(format!("step {i}: `command` is required")))?;
        if id == "tools.playMacro" {
            return Err(CmdError::Params(format!("step {i}: a macro can't play a macro")));
        }
        let params = step.get("params").cloned().unwrap_or_else(|| json!({}));
        s.run(id, &params).map_err(|e| CmdError::Failed(format!("step {i} ({id}): {e}")))?;
    }
    Ok(json!({"steps": steps.len()}))
}
