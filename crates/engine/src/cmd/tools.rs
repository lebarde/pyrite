//! Tools: word count, templates, the daily note, macro recording and playback. A macro is a
//! list of (command, params): the same thing an agent sends, so recorded macros double as
//! scripts.

use crate::shows::{List, Shows};
use serde_json::{Value, json};

use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

params! {
    pub struct Agent {
        /// Forget the requests.
        clear: Option<bool>,
    }
}

params! {
    pub struct Daily {
        /// "YYYY-MM-DD" (default: today, local time).
        date: Option<String>,
    }
}

params! {
    pub struct Template {
        /// A note of the template folder; without it: the list of templates.
        name: Option<String>,
        /// `YYYY-MM-DD[THH:MM[:SS]]` (default: the local time).
        now: Option<String>,
    }
}

crate::choice! {
    pub enum Action {
        Start = "start",
        /// answers the steps, ready for tools.playMacro
        Stop = "stop",
    }
}

params! {
    pub struct Record {
        /// Default: start, or stop while recording.
        action: Option<Action>,
    }
}

params! {
    /// One step of a macro.
    pub struct Step {
        /// A command id.
        command: String,
        /// Its parameters (default: {}).
        params: Option<Value>,
    }
}

params! {
    pub struct Play {
        /// At most 10000; a macro can't play a macro.
        steps: Vec<Step>,
    }
}

/// Steps a macro may contain.
const MAX_MACRO_STEPS: usize = 10_000;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("tools.agentControl", "Inspect Agent Control", "Tools › Agent", agent_control)
            .shows(Shows::Agents)
            .unrecorded()
            .note("the channel agents reach this session on, how many requests they made, the last ones")
            .example(r#"{}"#)
            .keeps_document(),
        CommandSpec::new("tools.wordCount", "Word Count", "Review › Proofing", word_count).unrecorded().keeps_document(),
        CommandSpec::new("tools.openDailyNote", "Open Today's Daily Note", "Tools › Notes", daily_note).unrecorded()
            .example(r#"{"date": "2026-10-20"}"#)
            .when(|s| if s.vault_root.is_some() { None } else { Some("no vault is open") })
            .loads(),
        CommandSpec::new("tools.insertTemplate", "Insert Template", "Tools › Notes", insert_template)
            .shows(Shows::Picks("name", List::Templates))
            .unrecorded()
            .note("replaces {{title}}, {{date}}, {{time}}, {{date:FORMAT}}, {{time:FORMAT}}; the template's properties are added to the note's")
            .example(r#"{}"#)
            .when(|s| {
                if s.vault_root.is_none() {
                    Some("no vault is open")
                } else if s.options.templates_folder.is_empty() {
                    Some("choose a template folder in Settings › Templates")
                } else {
                    None
                }
            }),
        CommandSpec::new("tools.recordMacro", "Record Macro", "View › Macros", record).unrecorded()
            .example(r#"{"action": "start"}"#)
            .keeps_document(),
        CommandSpec::new("tools.playMacro", "Play Macro", "View › Macros", play)
            .not_in_palette().unrecorded()
            .example(
                r#"{"steps": [{"command": "caret.docEnd"}, {"command": "text.insert", "params": {"text": "!"}}]}"#,
            ),
    ]
}

fn word_count(s: &mut Session, _: NoParams) -> CmdResult {
    Ok(json!({"words": s.tab.doc.word_count(), "characters": s.tab.doc.plain_text().chars().count()}))
}

/// The notes of the template folder, by their path in it without `.md` (`Meeting`,
/// `work/Weekly`).
fn templates(s: &Session) -> Vec<String> {
    let folder = format!("{}/", s.options.templates_folder);
    let mut out: Vec<String> = s
        .graph
        .notes()
        .filter_map(|n| n.as_str().strip_prefix(folder.as_str()))
        .map(|n| n.strip_suffix(".md").unwrap_or(n).to_string())
        .collect();
    out.sort_by_key(|n| n.to_lowercase());
    out
}

/// `{{title}}`, `{{date}}`, `{{time}}`, `{{date:FORMAT}}` and `{{time:FORMAT}}` replaced; any
/// other `{{…}}` is left as it is.
pub fn fill_template(text: &str, title: &str, now: &crate::clock::DateTime, date_fmt: &str, time_fmt: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let (before, after) = (rest.get(..start).unwrap_or(""), rest.get(start.saturating_add(2)..).unwrap_or(""));
        out.push_str(before);
        let Some(end) = after.find("}}") else {
            out.push_str("{{");
            rest = after;
            continue;
        };
        let inner = after.get(..end).unwrap_or("").trim();
        let (name, fmt) = match inner.split_once(':') {
            Some((n, f)) => (n.trim(), Some(f.trim())),
            None => (inner, None),
        };
        let value = match (name.to_ascii_lowercase().as_str(), fmt) {
            ("title", None) => Some(title.to_string()),
            ("date", f) => Some(crate::clock::format(f.unwrap_or(date_fmt), now)),
            ("time", f) => Some(crate::clock::format(f.unwrap_or(time_fmt), now)),
            _ => None,
        };
        match value {
            Some(v) => out.push_str(&v),
            None => {
                out.push_str("{{");
                out.push_str(after.get(..end).unwrap_or(""));
                out.push_str("}}");
            }
        }
        rest = after.get(end.saturating_add(2)..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

/// Insert a template at the caret (Obsidian's core Templates plugin): its body replaces the
/// selection, its properties join the note's (a property the note has already is kept).
fn insert_template(s: &mut Session, v: Template) -> CmdResult {
    let list = templates(s);
    let Some(name) = v.name.as_deref() else { return Ok(json!({"templates": list})) };
    let name = name.strip_suffix(".md").unwrap_or(name);
    if !list.iter().any(|t| t == name) {
        return Err(CmdError::Params(format!("no template `{name}` in the folder `{}`", s.options.templates_folder)));
    }
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let rel = pyrite_model::VaultPath::new(&format!("{}/{name}.md", s.options.templates_folder))?;
    let text = io::read_text(&s.access, &root.join(rel.as_str()), pyrite_model::MAX_DOC_BYTES)?;
    let now = match v.now.as_deref() {
        Some(t) => crate::clock::DateTime::parse(t)
            .ok_or_else(|| CmdError::Params("`now` is YYYY-MM-DD, YYYY-MM-DDTHH:MM or YYYY-MM-DDTHH:MM:SS".into()))?,
        None => crate::clock::now(),
    };
    let title = match s.tab.path.as_deref().and_then(|p| p.file_stem()).and_then(|t| t.to_str()) {
        Some(t) => t.to_string(),
        None if !s.tab.doc.title.is_empty() => s.tab.doc.title.clone(),
        None => "Untitled".to_string(),
    };
    let filled = fill_template(&text, &title, &now, &s.options.date_format, &s.options.time_format);
    let template = pyrite_formats::read(pyrite_formats::Format::Markdown, filled.as_bytes())?;
    let mut added = Vec::new();
    for (k, val) in &template.frontmatter {
        if !s.tab.doc.frontmatter.contains_key(k) {
            s.tab.doc.frontmatter.insert(k.clone(), val.clone());
            added.push(k.clone());
        }
    }
    let body: Vec<&str> = template.blocks.iter().map(|b| b.text.as_str()).collect();
    let body = body.join("\n");
    if !body.is_empty() {
        s.run("text.insert", &json!({"text": body}))?;
    }
    Ok(json!({"template": name, "properties": added, "caret": s.tab.sel.focus}))
}

fn record(s: &mut Session, v: Record) -> CmdResult {
    let action = v.action.unwrap_or(if s.recording.is_some() { Action::Stop } else { Action::Start });
    match action {
        Action::Start => {
            s.recording = Some(Vec::new());
            Ok(json!({"recording": true}))
        }
        Action::Stop => {
            let steps = s.recording.take().ok_or_else(|| CmdError::Disabled("not recording".into()))?;
            let steps: Vec<Value> = steps.into_iter().map(|(c, p)| json!({"command": c, "params": p})).collect();
            Ok(json!({"steps": steps}))
        }
    }
}

/// All steps or none: the first failing step fails the macro and `Session::run` rolls back.
fn play(s: &mut Session, v: Play) -> CmdResult {
    let steps = v.steps;
    if steps.len() > MAX_MACRO_STEPS {
        return Err(CmdError::Params(format!("at most {MAX_MACRO_STEPS} steps")));
    }
    for (i, step) in steps.iter().enumerate() {
        let id = step.command.as_str();
        if id == "tools.playMacro" {
            return Err(CmdError::Params(format!("step {i}: a macro can't play a macro")));
        }
        let params = step.params.clone().unwrap_or_else(|| json!({}));
        s.run(id, &params).map_err(|e| CmdError::Failed(format!("step {i} ({id}): {e}")))?;
    }
    Ok(json!({"steps": steps.len()}))
}

fn today() -> String {
    crate::clock::format("YYYY-MM-DD", &crate::clock::now())
}

/// Open the daily note `YYYY-MM-DD.md` at the vault's root, created empty if needed.
fn daily_note(s: &mut Session, v: Daily) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("no vault is open".into()))?;
    let date = match v.date.as_deref() {
        Some(d) => {
            let ok = d.len() == 10
                && d.char_indices().all(|(i, c)| if i == 4 || i == 7 { c == '-' } else { c.is_ascii_digit() });
            if !ok {
                return Err(CmdError::Params("`date` is YYYY-MM-DD".into()));
            }
            d.to_string()
        }
        None => today(),
    };
    let path = root.join(format!("{date}.md"));
    let created = !io::exists(&s.access, &path);
    if created {
        io::create_file(&s.access, &path)?;
    }
    s.run("file.open", &json!({"path": path}))?;
    s.loaded = true;
    Ok(json!({"note": format!("{date}.md"), "created": created}))
}

fn agent_control(s: &mut Session, v: Agent) -> CmdResult {
    if v.clear == Some(true) {
        s.agents.recent.clear();
    }
    let a = &s.agents;
    Ok(json!({
        "channel": a.channel,
        "listening": a.channel.is_some(),
        "author": s.author,
        "count": a.count,
        "failed": a.failed,
        "recent": a.recent,
        "commands": s.registry().all().len(),
    }))
}
