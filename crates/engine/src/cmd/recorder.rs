//! The audio recorder ([`crate::recorder`]): started, stopped, and what it records, for agents.

use serde_json::json;

use crate::recorder::Request;
use crate::{CmdError, CmdResult, CommandSpec, Session, io, params};

params! {
    pub struct Toggle {
        /// `toggle` (default: start, or stop what records), `start`, `stop`, or `status` (what
        /// records, changing nothing).
        action: Option<String>,
    }
}

const ACTIONS: &[&str] = &["toggle", "start", "stop", "status"];

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("audio.toggleRecording", "Start or Stop Recording", "Audio recorder", toggle)
            .note("records the microphone into the attachments folder (`Recording 20261122153100.wav`); stopped, the recording is embedded at the caret of the open note, else opened")
            .example(r#"{"action": "start"}"#),
    ]
}

fn toggle(s: &mut Session, v: Toggle) -> CmdResult {
    let action = v.action.as_deref().unwrap_or("toggle");
    if !ACTIONS.contains(&action) {
        return Err(CmdError::Params(format!("`action` is one of {}", ACTIONS.join(", "))));
    }
    let recording = s.recorder.recording;
    match action {
        "status" => Ok(json!(s.recorder)),
        "start" | "toggle" if !recording => start(s),
        "stop" | "toggle" if recording => stop(s),
        "stop" => Err(CmdError::Disabled("nothing is being recorded".into())),
        _ => Ok(json!(s.recorder)),
    }
}

fn start(s: &mut Session) -> CmdResult {
    let root = s.vault_root.clone().ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    let dir = crate::attachments::folder(s).ok_or_else(|| CmdError::Disabled("open a vault first".into()))?;
    io::ensure_folder(&s.access, &dir)?;
    let name = crate::clock::format("[Recording ]YYYYMMDDHHmmss", &crate::clock::now());
    let file = io::free_name(&dir, &name, "wav");
    if io::vault_relative(&root, &file).is_none() {
        return Err(CmdError::Params("the attachments folder must be inside the vault".into()));
    }
    let file = s.access.check_write(&file)?;
    s.recorder.requests.push(Request::Start { file: file.clone() });
    s.recorder = crate::recorder::Recorder {
        recording: true,
        file: Some(file),
        requests: std::mem::take(&mut s.recorder.requests),
        ..Default::default()
    };
    Ok(json!(s.recorder))
}

/// Whether the active tab shows a note (where a recording is embedded).
fn note_open(s: &Session) -> bool {
    let t = &s.tab;
    t.path.is_some() && t.media.is_none() && t.canvas.is_none() && t.base.is_none() && t.graph_view.is_none()
}

fn stop(s: &mut Session) -> CmdResult {
    s.recorder.requests.push(Request::Stop);
    s.recorder.recording = false;
    let Some(file) = s.recorder.file.clone() else { return Ok(json!(s.recorder)) };
    // The recorder makes the file on its first frame; none: nothing was heard.
    if !io::exists(&s.access, &file) {
        return Err(CmdError::Failed("nothing was recorded".into()));
    }
    s.files_version = s.files_version.wrapping_add(1);
    let embed = if note_open(s) {
        super::file::embed_file(s, &file, true)?.get("embed").cloned()
    } else {
        super::nav::recording(s, |s| super::media::open_path(s, &file, false, None))?;
        None
    };
    let mut answer = json!(s.recorder);
    if let (Some(embed), Some(o)) = (embed, answer.as_object_mut()) {
        o.insert("embed".into(), embed);
    }
    Ok(answer)
}
