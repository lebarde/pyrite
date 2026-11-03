//! The user's language (owner's request, 2026-11-03: i18n step 1, French; step 2, Spanish,
//! Portuguese, German, Italian): Settings › General
//! › Language. "auto" follows the system's language (the window and the command line read it
//! at startup); `PYRITE_LANG` (`fr`, `en`) overrides both. The choice is the user's, not a
//! vault's: it is kept in the cache folder ([`crate::io::cache_dir`]), in `language.json`, when
//! the session's binary asks ([`Session::remember_language`]); tests and embedders leave it
//! alone. The text itself is [`pyrite_i18n`]'s: the language is set on the thread that runs
//! the command (the window's), so agents on other threads keep reading English.

use std::path::Path;

use pyrite_i18n::Lang;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::params::NoParams;
use crate::{CmdError, CmdResult, CommandSpec, FileAccess, Session, io, params};

/// The file in the cache folder.
pub const FILE: &str = "language.json";
const MAX_BYTES: usize = 4 * 1024;

params! {
    pub struct SetLanguage {
        /// `auto` (the system's), or a language's code: `en`, `fr`, `de`, `zh-Hans`… (see
        /// app.language's `available`)
        language: String,
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("app.setLanguage", "Language", "Settings › General", set_language)
            .note("the language of the menus, settings and messages; auto: the system's")
            .example(r#"{"language": "fr"}"#)
            .keeps_document(),
        CommandSpec::new("app.language", "Current Language", "Settings › General", language)
            .note("the language shown, the choice made, the system's, and those Pyrite speaks")
            .keeps_document(),
    ]
}

/// What the user chose: `auto`, or a language's code.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    language: String,
}

/// The saved choice (`auto` when there is none or it can't be read).
pub fn read(file: &Path) -> String {
    let access = FileAccess::Unrestricted;
    if !io::exists(&access, file) {
        return "auto".into();
    }
    io::read_text(&access, file, MAX_BYTES)
        .ok()
        .and_then(|t| serde_json::from_str::<Saved>(&t).ok())
        .map(|s| s.language)
        .filter(|l| l == "auto" || Lang::from_code(l).is_some())
        .unwrap_or_else(|| "auto".into())
}

fn write(file: &Path, choice: &str) -> Result<(), CmdError> {
    let text = serde_json::to_string_pretty(&Saved { language: choice.to_string() })
        .map_err(|e| CmdError::Failed(format!("couldn't write the language: {e}")))?;
    io::write_text(&FileAccess::Unrestricted, file, &text).map(|_| ())
}

/// The language shown: `PYRITE_LANG`, else the choice, else the system's, else English.
pub fn resolve(env: Option<&str>, choice: &str, system: Option<Lang>) -> Lang {
    env.and_then(pyrite_i18n::detect).or_else(|| Lang::from_code(choice)).or(system).unwrap_or_default()
}

/// At startup, before any session: the language the user's choice (if saved), `PYRITE_LANG`
/// and the system's locale give, shown on this thread (the command line's).
pub fn startup(system: Option<&str>) -> Lang {
    let choice = io::cache_dir().map(|d| d.join(FILE)).map_or_else(|| "auto".into(), |f| read(&f));
    let env = std::env::var("PYRITE_LANG").ok();
    let l = resolve(env.as_deref(), &choice, system.and_then(pyrite_i18n::detect));
    pyrite_i18n::set_language(l);
    l
}

impl Session {
    /// Keep the user's language choice (the desktop app and the command line do) and show
    /// the language it gives on this thread; `system`: the system's locale (`fr-FR`).
    pub fn remember_language(&mut self, system: Option<&str>) {
        self.language_file = io::cache_dir().map(|d| d.join(FILE));
        self.language_choice = self.language_file.as_deref().map_or_else(|| "auto".into(), read);
        self.system_language = system.and_then(pyrite_i18n::detect);
        self.apply_language();
    }

    /// The language shown, from the choice, the system's and `PYRITE_LANG`.
    pub fn shown_language(&self) -> Lang {
        let env = std::env::var("PYRITE_LANG").ok();
        resolve(env.as_deref(), &self.language_choice, self.system_language)
    }

    fn apply_language(&self) {
        pyrite_i18n::set_language(self.shown_language());
    }
}

fn set_language(s: &mut Session, v: SetLanguage) -> CmdResult {
    let choice = match v.language.as_str() {
        "auto" => "auto".to_string(),
        code => Lang::from_code(code)
            .map(|l| l.code().to_string())
            .ok_or_else(|| CmdError::Params(format!("unknown language `{code}`: auto or one of app.language's")))?,
    };
    if let Some(file) = s.language_file.clone() {
        write(&file, &choice)?;
    }
    s.language_choice = choice;
    s.apply_language();
    language(s, NoParams {})
}

fn language(s: &mut Session, _: NoParams) -> CmdResult {
    let langs: Vec<_> = Lang::ALL.iter().map(|l| json!({"code": l.code(), "name": l.name()})).collect();
    Ok(json!({
        "language": s.shown_language().code(),
        "choice": s.language_choice,
        "system": s.system_language.map(Lang::code),
        "available": langs,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_comes_from_the_environment_the_choice_then_the_system() {
        assert_eq!(resolve(Some("fr_FR.UTF-8"), "en", Some(Lang::En)), Lang::Fr);
        assert_eq!(resolve(None, "fr", Some(Lang::En)), Lang::Fr);
        assert_eq!(resolve(None, "auto", Some(Lang::Fr)), Lang::Fr);
        assert_eq!(resolve(Some("ar"), "auto", None), Lang::En, "a language Pyrite doesn't speak: English");
        assert_eq!(resolve(Some("de_AT.UTF-8"), "auto", None), Lang::De);
    }

    #[test]
    fn the_choice_is_saved_for_the_user_and_read_back() {
        let any = FileAccess::Unrestricted;
        let dir = std::env::temp_dir().join(format!("pyrite-language-{}", std::process::id()));
        io::ensure_folder(&any, &dir).unwrap();
        let file = dir.join(FILE);
        assert_eq!(read(&file), "auto", "nothing saved yet");
        let mut s = Session::new(pyrite_model::Document::from_text("").unwrap());
        s.language_file = Some(file.clone());
        s.run("app.setLanguage", &json!({"language": "fr"})).unwrap();
        assert_eq!(read(&file), "fr");
        assert_eq!(pyrite_i18n::language(), Lang::Fr, "shown on this thread at once");
        assert_eq!(pyrite_i18n::tr("Insert Table"), "Insérer un tableau");
        let r = s.run("app.language", &json!({})).unwrap();
        assert_eq!(r["choice"], "fr");
        s.run("app.setLanguage", &json!({"language": "auto"})).unwrap();
        assert_eq!(pyrite_i18n::language(), Lang::En, "auto, no system language: English");
        io::write_text(&any, &file, "not json").unwrap();
        assert_eq!(read(&file), "auto", "an unreadable file is no choice");
        io::delete_file(&any, &file).unwrap();
    }
}
