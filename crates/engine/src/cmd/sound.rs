//! A sound or a video played in a note or in its tab ([`crate::sound`]): played, paused, moved
//! through, stopped; what plays, for agents. One plays at a time: a video takes a sound's place.

use serde_json::json;

use crate::media::{MediaKind, kind_of};
use crate::shows::{List, Shows};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct Play {
        /// A sound file (a video file for `embed.video`), in the vault when relative; default:
        /// the one playing or paused, else the active tab's.
        path: Option<String>,
        /// `toggle` (default: play, or pause what plays), `play`, `pause`, `seek` (to `at`),
        /// `stop`, or `status` (what plays, changing nothing).
        action: Option<String>,
        /// Where to play from or go to, in seconds.
        at: Option<f64>,
    }
}

const ACTIONS: &[&str] = &["toggle", "play", "pause", "seek", "stop", "status"];

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("embed.audio", "Play or Pause Sound", "Media", play)
            .shows(Shows::Picks("path", List::Files))
            .note("one sound at a time, embedded in a note (`![[x.mp3]]`) or in its tab; answers what plays: `file`, `playing`, `at` and `duration` in seconds")
            .example(r#"{"path": "memo.mp3", "action": "play", "at": 12.5}"#)
            .keeps_document(),
        CommandSpec::new("embed.video", "Play or Pause Video", "Media", play_video)
            .shows(Shows::Picks("path", List::Files))
            .note("one video at a time, in the place of a sound, embedded in a note (`![[x.mp4]]`) or in its tab; drawn by the system's FFmpeg in the desktop app; answers what plays, as `embed.audio`")
            .example(r#"{"path": "trip.mp4", "action": "toggle"}"#)
            .keeps_document(),
    ]
}

/// The file of `kind` asked for: `path`, else the one playing or paused, else the active tab's.
fn media_file(s: &Session, path: Option<&str>, kind: MediaKind) -> Result<Option<std::path::PathBuf>, CmdError> {
    let file = match path {
        Some(p) => super::file::resolve_path(s, p),
        None => match (&s.sound.file, &s.tab.media) {
            (Some(f), _) if kind_of(f) == Some(kind) => f.clone(),
            (_, Some(m)) if m.kind == kind => m.path.clone(),
            _ => return Ok(None),
        },
    };
    let canon = s.access.check_read(&file)?;
    if kind_of(&canon) != Some(kind) {
        let what = if kind == MediaKind::Video { "a video" } else { "a sound" };
        return Err(CmdError::Params(format!("{} isn't {what} file", canon.display())));
    }
    Ok(Some(canon))
}

fn play(s: &mut Session, v: Play) -> CmdResult {
    play_kind(s, v, MediaKind::Audio)
}

fn play_video(s: &mut Session, v: Play) -> CmdResult {
    play_kind(s, v, MediaKind::Video)
}

fn play_kind(s: &mut Session, v: Play, kind: MediaKind) -> CmdResult {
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
    let Some(file) = media_file(s, v.path.as_deref(), kind)? else {
        if v.path.is_none() && s.vault_root.is_some() {
            return super::file::files_to_choose(s, |p| kind_of(std::path::Path::new(p)) == Some(kind));
        }
        return Err(CmdError::Params("nothing is playing: give its `path`".into()));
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
