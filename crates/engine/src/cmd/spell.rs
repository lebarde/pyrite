//! Spell checking ([`crate::spell`]): checking, suggestions, the words added, the dictionaries. The
//! dictionaries and the words are the person's, not a vault's: they follow them from one to the next.

use crate::shows::{Dialog, Shows};
use serde_json::{Value, json};

use crate::dictionaries;
use crate::params::NoParams;
use crate::spell::{self, MAX_WORD_BYTES};
use crate::{CmdError, CmdResult, CommandSpec, Session, params};

/// Suggestions an answer holds, by default and at most.
const SUGGESTIONS: usize = 5;
const MAX_SUGGESTIONS: usize = 50;

params! {
    pub struct Enabled {
        /// Default: the other way round.
        value: Option<bool>,
    }
}

params! {
    pub struct Check {
        /// Default: the open note.
        text: Option<String>,
    }
}

params! {
    pub struct Suggest {
        word: String,
        /// At most 50.
        limit: Option<usize> = 5,
    }
}

params! {
    pub struct Word {
        word: String,
    }
}

params! {
    pub struct Language {
        /// A dictionary's name, from spell.dictionaries.
        language: String,
        /// Default: the other way round.
        value: Option<bool>,
    }
}

params! {
    pub struct Download {
        /// From spell.dictionaries' `downloadable`.
        language: String,
        /// Must be true: the file comes from GitHub, which sees who asks.
        accept_network: Option<bool>,
    }
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    let place = "Settings › Spell check";
    vec![
        CommandSpec::new("spell.toggle", "Toggle Spell Check", place, toggle)
            .example(r#"{"value": true}"#)
            .keeps_document(),
        CommandSpec::new("spell.dictionaries", "List Dictionaries", place, dictionaries)
            .note("those found on this computer, whether in use")
            .example("{}")
            .keeps_document(),
        CommandSpec::new("spell.toggleLanguage", "Use Dictionary", place, toggle_language)
            .not_in_palette()
            .note("uses it too, or stops using it")
            .example(r#"{"language": "fr"}"#)
            .when(|s| if s.spell.folders.is_empty() { Some("no dictionary folder") } else { None })
            .keeps_document(),
        CommandSpec::new("spell.download", "Download Dictionary", place, download)
            .shows(Shows::Asks(&["acceptNetwork"], Dialog::Download))
            .note("goes on the network, to GitHub; a window asks first")
            .example(r#"{"language": "fr", "acceptNetwork": true}"#)
            .when(|s| if s.spell.downloads().is_none() { Some("dictionaries aren't kept here") } else { None })
            .keeps_document(),
        CommandSpec::new("spell.check", "Check Spelling", place, check)
            .note("answers {\"misspelled\": [{\"block\", \"start\", \"end\", \"word\"}]}, by the note's lines")
            .example(r#"{"text": "Bonjuor"}"#)
            .keeps_document(),
        CommandSpec::new("spell.suggest", "Suggest Spellings", place, suggest)
            .not_in_palette()
            .example(r#"{"word": "bonjuor"}"#)
            .keeps_document(),
        CommandSpec::new("spell.addWord", "Add to Dictionary", place, add_word)
            .note("the user's own list, for every vault")
            .example(r#"{"word": "Pyrite"}"#)
            .keeps_document(),
        CommandSpec::new("spell.removeWord", "Remove from Dictionary", place, remove_word)
            .example(r#"{"word": "Pyrite"}"#)
            .keeps_document(),
    ]
}

fn toggle(s: &mut Session, v: Enabled) -> CmdResult {
    let on = v.value.unwrap_or(!s.spell.is_enabled());
    s.spell.set_enabled(on)?;
    Ok(json!({"enabled": on, "active": s.spell.is_active()}))
}

fn dictionaries(s: &mut Session, _: NoParams) -> CmdResult {
    let used = s.spell.languages();
    let list: Vec<Value> = spell::found(&s.spell.folders)
        .iter()
        .map(|f| json!({"name": f.name, "path": f.aff, "used": used.contains(&f.name.as_str())}))
        .collect();
    let downloadable: Vec<Value> =
        dictionaries::CATALOG.iter().map(|(code, name)| json!({"language": code, "name": name})).collect();
    Ok(
        json!({"enabled": s.spell.is_enabled(), "dictionaries": list, "downloadable": downloadable, "problem": s.spell.problem()}),
    )
}

fn download(s: &mut Session, v: Download) -> CmdResult {
    if v.accept_network != Some(true) {
        return Err(CmdError::Params("this goes on the network: `acceptNetwork` must be true".into()));
    }
    let folder = s.spell.downloads().ok_or_else(|| CmdError::Disabled("dictionaries aren't kept here".into()))?;
    dictionaries::download(&v.language, &folder)?;
    let language = s.spelling_language();
    s.spell.reload(&language);
    if !s.spell.languages().contains(&v.language.as_str()) {
        s.spell.toggle(&v.language, &language)?;
    }
    Ok(json!({"languages": s.spell.languages()}))
}

fn toggle_language(s: &mut Session, v: Language) -> CmdResult {
    let used = s.spell.languages().contains(&v.language.as_str());
    if v.value.unwrap_or(!used) != used {
        let language = s.spelling_language();
        s.spell.toggle(&v.language, &language)?;
    }
    Ok(json!({"languages": s.spell.languages(), "problem": s.spell.problem()}))
}

fn check(s: &mut Session, v: Check) -> CmdResult {
    let own;
    let doc = match v.text.as_deref() {
        Some(text) => {
            own = pyrite_model::Document::from_text(text)?;
            &own
        }
        None => &s.tab.doc,
    };
    let mut out = Vec::new();
    for (i, b) in doc.blocks.iter().enumerate() {
        for r in s.spell.misspelled(b) {
            let word = b.text.get(r.clone()).unwrap_or("");
            out.push(json!({"block": i, "start": r.start, "end": r.end, "word": word}));
        }
    }
    Ok(json!({"active": s.spell.is_active(), "misspelled": out}))
}

/// A word of a command, checked.
fn a_word(word: &str) -> Result<&str, CmdError> {
    let w = word.trim();
    if w.is_empty() || w.len() > MAX_WORD_BYTES || w.contains(char::is_whitespace) {
        return Err(CmdError::Params(format!("a word, of at most {MAX_WORD_BYTES} bytes")));
    }
    Ok(w)
}

fn suggest(s: &mut Session, v: Suggest) -> CmdResult {
    let limit = v.limit.unwrap_or(SUGGESTIONS).min(MAX_SUGGESTIONS);
    let word = a_word(&v.word)?;
    Ok(json!({"word": word, "suggestions": spell::suggest(&s.spell.dictionaries(), word, limit)}))
}

fn add_word(s: &mut Session, v: Word) -> CmdResult {
    s.spell.add_word(a_word(&v.word)?)?;
    Ok(json!({"word": v.word.trim()}))
}

fn remove_word(s: &mut Session, v: Word) -> CmdResult {
    let removed = s.spell.remove_word(a_word(&v.word)?)?;
    Ok(json!({"word": v.word.trim(), "removed": removed}))
}
