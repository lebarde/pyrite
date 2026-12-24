//! Pictures from the internet ([`crate::remote`]): shown in a note after consent, and the
//! vault's setting.

use serde_json::json;

use crate::remote::{self, RemotePictures};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

params! {
    pub struct ShowRemote {
        /// For every note of the vault from now on (the setting becomes `always`), not only
        /// the active one while the window is open.
        always: Option<bool>,
    }
}

params! {
    pub struct SetRemote {
        value: RemotePictures,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("embed.externalImage", "Show Pictures from the Internet", "Media", show)
            .note("the active note's pictures from the internet (`![](https://…)`) load, while the window is open; `always`: for every note, from now on. Loading one tells its server your address. Answers how many the note has")
            .example(r#"{"always": false}"#)
            .when(|s| if s.tab.path.is_none() && !s.tab_is_empty() { Some("save the note first") } else { None })
            .keeps_document(),
        CommandSpec::new("embed.setRemotePictures", "Pictures from the Internet", "Settings › Files and links", set)
            .note("whether pictures from the internet load: `ask` (a banner at the top of the note asks first), `always` or `never`; kept with the vault")
            .example(r#"{"value": "never"}"#)
            .keeps_document(),
    ]
}

fn show(s: &mut Session, v: ShowRemote) -> CmdResult {
    let count = remote::count(&s.tab.doc);
    if v.always == Some(true) {
        s.options.remote_pictures = RemotePictures::Always;
        return super::options::done(s, json!({"pictures": count, "setting": "always"}));
    }
    if s.options.remote_pictures == RemotePictures::Never {
        return Err(CmdError::Disabled("pictures from the internet are turned off in the settings".into()));
    }
    let note = s.tab.path.clone().ok_or_else(|| CmdError::Disabled("save the note first".into()))?;
    s.remote_shown.insert(note);
    Ok(json!({"pictures": count, "setting": s.options.remote_pictures.as_str()}))
}

fn set(s: &mut Session, v: SetRemote) -> CmdResult {
    s.options.remote_pictures = v.value;
    super::options::done(s, json!({"value": v.value.as_str()}))
}
