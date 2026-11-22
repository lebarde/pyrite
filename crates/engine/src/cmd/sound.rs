//! A sound played in a note or in its tab ([`crate::sound`]): played, paused, moved through,
//! stopped; what plays, for agents.

use serde_json::json;

use crate::media::{MediaKind, kind_of};
use crate::shows::{List, Shows};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct Play {
        /// A sound file (in the vault when relative); default: the sound playing or paused, else
        /// the active tab's.
        path: Option<String>,
        /// `toggle` (default: play, or pause what plays), `play`, `pause`, `seek` (to `at`),
        /// `stop`, or `status` (what plays, changing nothing).
        action: Option<String>,
        /// Where to play from or go to, in seconds.
        at: Option<f64>,
    }
}

const ACTIONS: &[&str] = &["toggle", "play", "pause", "seek", "stop", "status"];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("embed.audio", "Play or Pause Sound", "Media", play)
            .shows(Shows::Picks("path", List::Files))
            .note("one sound at a time, embedded in a note (`![[x.mp3]]`) or in its tab; answers what plays: `file`, `playing`, `at` and `duration` in seconds")
            .example(r#"{"path": "memo.mp3", "action": "play", "at": 12.5}"#)
            .keeps_document(),
    ]
}

/// The sound file asked for: `path`, else the sound playing or paused, else the active tab's.
fn sound_file(s: &Session, path: Option<&str>) -> Result<Option<std::path::PathBuf>, CmdError> {
    let file = match path {
        Some(p) => super::file::resolve_path(s, p),
        None => match (&s.sound.file, &s.tab.media) {
            (Some(f), _) => f.clone(),
            (None, Some(m)) if m.kind == MediaKind::Audio => m.path.clone(),
            _ => return Ok(None),
        },
    };
    let canon = s.access.check_read(&file)?;
    if kind_of(&canon) != Some(MediaKind::Audio) {
        return Err(CmdError::Params(format!("{} isn't a sound file", canon.display())));
    }
    Ok(Some(canon))
}

fn play(s: &mut Session, v: Play) -> CmdResult {
    let action = v.action.as_deref().unwrap_or("toggle");
    if !ACTIONS.contains(&action) {
        return Err(CmdError::Params(format!("`action` is one of {}", ACTIONS.join(", "))));
    }
    if action == "status" {
        return Ok(json!(s.sound));
    }
    if action == "stop" {
        s.sound.stop();
        return Ok(json!(s.sound));
    }
    let Some(file) = sound_file(s, v.path.as_deref())? else {
        if v.path.is_none() && s.vault_root.is_some() {
            return super::file::files_to_choose(s, |p| kind_of(std::path::Path::new(p)) == Some(MediaKind::Audio));
        }
        return Err(CmdError::Params("no sound is playing: give its `path`".into()));
    };
    let same = s.sound.is(&file);
    match action {
        "pause" if same => s.sound.pause(),
        "pause" => {}
        "seek" => {
            let at = v.at.ok_or_else(|| CmdError::Params("`seek` needs `at`, in seconds".into()))?;
            if same { s.sound.seek(at) } else { s.sound.play(file, Some(at)) }
        }
        "toggle" if same && s.sound.playing => s.sound.pause(),
        _ => s.sound.play(file, v.at),
    }
    Ok(json!(s.sound))
}
