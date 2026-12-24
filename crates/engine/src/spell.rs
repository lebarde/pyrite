//! Spell checking: Hunspell dictionaries (`.aff` and `.dic` files) read by the `spellbook`
//! crate. Pyrite carries none: it reads those of the system, of `PYRITE_DICT_DIRS`, and those
//! the user downloaded ([`crate::cmd::spell`]), from [`Spell::folders`].
//!
//! What the user chose and the words they added are theirs, not a vault's: they live in the
//! cache folder, when the session's binary asks ([`Session::remember_spell`]); tests and
//! embedders leave them alone. A dictionary is parsed when it is first needed; a word costs
//! about 5 µs, suggestions 10 to 250 ms (French, 2026-11-06, release build: [`suggest`] belongs on
//! another thread than a window's).

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pyrite_model::Block;
use pyrite_render::words::words;
use serde::{Deserialize, Serialize};
use spellbook::Dictionary;

use crate::{CmdError, FileAccess, Session, io};

/// The file of the choices, in the cache folder.
const SETTINGS_FILE: &str = "spell.json";
/// The file of the words added, one a line, in the cache folder.
const WORDS_FILE: &str = "spell-words.txt";
/// The folder of the dictionaries downloaded, in the cache folder.
pub const DICTIONARIES: &str = "dictionaries";
/// Biggest `.aff` or `.dic` read: the largest Hunspell dictionaries are some tens of MB.
const MAX_DICTIONARY_BYTES: usize = 128 * 1024 * 1024;
/// Biggest file of added words read.
const MAX_WORDS_BYTES: usize = 4 * 1024 * 1024;
/// The largest settings file read (`spelling.json`).
const MAX_SETTINGS_BYTES: usize = 64 * 1024;
/// Longest word looked at: a run of letters longer than any word costs the most to suggest for.
pub const MAX_WORD_BYTES: usize = 128;

/// What the user chose.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    enabled: bool,
    /// The dictionaries in use, by name. Empty: the one for the user's language, if any.
    languages: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { enabled: true, languages: Vec::new() }
    }
}

/// A dictionary parsed.
#[derive(Clone)]
struct Loaded {
    name: String,
    dictionary: Arc<Dictionary>,
}

/// The session's spell checker.
#[derive(Default)]
pub struct Spell {
    /// Where dictionaries are looked for, the first found winning.
    pub folders: Vec<PathBuf>,
    /// The cache folder, when the choices are kept.
    home: Option<PathBuf>,
    settings: Settings,
    loaded: Vec<Loaded>,
    words: BTreeSet<String>,
    /// What was tried to load failed, and why.
    problem: Option<String>,
    /// Changes when what is misspelled may have: a view keeps its results until then.
    version: u64,
}

impl std::fmt::Debug for Spell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spell").field("settings", &self.settings).field("words", &self.words.len()).finish()
    }
}

/// A dictionary found on disk: its name (`fr`, `en_GB`), and its `.aff` file (the `.dic` is
/// beside it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Its name.
    pub name: String,
    /// The rules' file.
    pub aff: PathBuf,
}

/// The dictionaries in `folders`, by name, each once.
pub fn found(folders: &[PathBuf]) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for aff in io::dictionary_files(folders) {
        let name = aff.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !name.is_empty() && !out.iter().any(|f| f.name == name) {
            out.push(Found { name, aff });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// ISO 8859-15 differs from ISO 8859-1 in these bytes.
const LATIN9: [(u8, char); 8] =
    [(0xA4, '€'), (0xA6, 'Š'), (0xA8, 'š'), (0xB4, 'Ž'), (0xB8, 'ž'), (0xBC, 'Œ'), (0xBD, 'œ'), (0xBE, 'Ÿ')];

/// The encoding an `.aff` file names (its `SET` line), in capitals; none: UTF-8.
fn encoding(aff: &[u8]) -> String {
    let lines = aff.split(|b| *b == b'\n');
    let set = lines.filter_map(|l| std::str::from_utf8(l).ok()).find_map(|l| l.trim().strip_prefix("SET "));
    set.map_or_else(|| "UTF-8".to_string(), |s| s.trim().to_ascii_uppercase())
}

/// A dictionary file's text. Many system dictionaries are still in Latin-1: `spellbook` reads
/// only UTF-8.
fn decode(bytes: Vec<u8>, encoding: &str) -> Result<String, CmdError> {
    let latin = |b: u8| char::from(b);
    match encoding {
        "UTF-8" => String::from_utf8(bytes).map_err(|e| CmdError::Failed(format!("not UTF-8: {e}"))),
        "ISO8859-1" | "ISO-8859-1" => Ok(bytes.into_iter().map(latin).collect()),
        "ISO8859-15" | "ISO-8859-15" => Ok(bytes
            .into_iter()
            .map(|b| LATIN9.iter().find(|(from, _)| *from == b).map_or_else(|| latin(b), |(_, to)| *to))
            .collect()),
        other => Err(CmdError::Failed(format!("the encoding {other} isn't read"))),
    }
}

/// Parse the dictionary at `aff`.
fn parse(aff: &Path) -> Result<Dictionary, CmdError> {
    let read = |p: &Path| io::read_bytes(&FileAccess::Unrestricted, p, MAX_DICTIONARY_BYTES);
    let aff_bytes = read(aff)?;
    let dic_bytes = read(&aff.with_extension("dic"))?;
    let set = encoding(&aff_bytes);
    // The `SET` line itself must then say what the text now is.
    let aff_text = decode(aff_bytes, &set)?;
    let aff_text = aff_text.replacen(&format!("SET {set}"), "SET UTF-8", 1);
    let dic_text = decode(dic_bytes, &set)?;
    Dictionary::new(&aff_text, &dic_text).map_err(|e| CmdError::Failed(format!("{}: {e}", aff.display())))
}

/// The dictionary to start with for language `code` (`fr`, `pt`): its exact name, else one
/// that starts with it.
fn for_language<'a>(found: &'a [Found], code: &str) -> Option<&'a Found> {
    let named = |f: &&Found| f.name.eq_ignore_ascii_case(code);
    let starts = |f: &&Found| {
        let n = f.name.to_ascii_lowercase();
        n.strip_prefix(&code.to_ascii_lowercase()).is_some_and(|r| r.starts_with(['_', '-']))
    };
    found.iter().find(named).or_else(|| found.iter().find(starts))
}

/// Up to `limit` suggestions for `word` (long: see the module). A plain function on
/// [`Spell::dictionaries`]: a window runs it on another thread.
pub fn suggest(dictionaries: &[Arc<Dictionary>], word: &str, limit: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if word.len() > MAX_WORD_BYTES {
        return out;
    }
    for d in dictionaries {
        let mut some = Vec::new();
        d.suggest(word, &mut some);
        out.extend(some.into_iter().filter(|w| !w.contains(' ')));
    }
    let mut seen = BTreeSet::new();
    out.retain(|w| seen.insert(w.clone()));
    out.truncate(limit);
    out
}

impl Spell {
    /// Whether words are being checked.
    pub fn is_active(&self) -> bool {
        self.settings.enabled && !self.loaded.is_empty()
    }

    /// Whether words are checked.
    pub fn is_enabled(&self) -> bool {
        self.settings.enabled
    }

    /// One more at each change: what was underlined with another must be looked at again.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Why the dictionaries can't be used, if they can't.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The names of the dictionaries in use.
    pub fn languages(&self) -> Vec<&str> {
        self.loaded.iter().map(|l| l.name.as_str()).collect()
    }

    /// The words the person added.
    pub fn added_words(&self) -> &BTreeSet<String> {
        &self.words
    }

    /// Where a dictionary downloaded goes; none when choices aren't kept.
    pub fn downloads(&self) -> Option<PathBuf> {
        self.home.as_ref().map(|h| h.join(DICTIONARIES))
    }

    /// The dictionaries in use, to suggest from on another thread.
    pub fn dictionaries(&self) -> Vec<Arc<Dictionary>> {
        self.loaded.iter().map(|l| Arc::clone(&l.dictionary)).collect()
    }

    fn changed(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    /// Load what the settings name (`language`: the user's, when they name nothing).
    fn load(&mut self, language: &str) {
        let on_disk = found(&self.folders);
        let start = for_language(&on_disk, language).map(|f| f.name.clone());
        let wanted = if self.settings.languages.is_empty() {
            start.into_iter().collect()
        } else {
            self.settings.languages.clone()
        };
        let mut loaded = Vec::new();
        self.problem = None;
        for name in wanted {
            let kept = self.loaded.iter().find(|l| l.name == name).cloned();
            let aff = on_disk.iter().find(|f| f.name == name).map(|f| f.aff.as_path());
            match (kept, aff) {
                (Some(l), _) => loaded.push(l),
                (None, Some(aff)) => match parse(aff) {
                    Ok(d) => loaded.push(Loaded { name, dictionary: Arc::new(d) }),
                    Err(e) => self.problem = Some(format!("{name}: {e}")),
                },
                (None, None) => {}
            }
        }
        self.loaded = loaded;
        self.changed();
    }

    /// Whether a dictionary in use, or the user, knows `word`.
    pub fn knows(&self, word: &str) -> bool {
        // Hunspell dictionaries write the typographic apostrophe the straight way, or the
        // other way round: either spelling of a word is the word.
        let other = || word.replace('’', "'");
        self.words.contains(word)
            || self.loaded.iter().any(|l| l.dictionary.check(word))
            || (word.contains('’') && self.loaded.iter().any(|l| l.dictionary.check(&other())))
    }

    /// The misspelled words of a line, as byte ranges. Code has none.
    pub fn misspelled(&self, block: &Block) -> Vec<Range<usize>> {
        if !self.is_active() || block.kind == pyrite_model::BlockKind::CodeBlock {
            return Vec::new();
        }
        let text = block.text.as_str();
        let wrong = |r: &Range<usize>| text.get(r.clone()).is_some_and(|w| w.len() <= MAX_WORD_BYTES && !self.knows(w));
        words(text, block.content_start()).into_iter().filter(wrong).collect()
    }

    fn save(&self) -> Result<(), CmdError> {
        let Some(home) = &self.home else { return Ok(()) };
        let file = home.join(SETTINGS_FILE);
        io::write_json::<Settings>(&FileAccess::Unrestricted, &file, MAX_SETTINGS_BYTES, &self.settings).map(|_| ())
    }

    fn save_words(&self) -> Result<(), CmdError> {
        let Some(home) = &self.home else { return Ok(()) };
        let mut text = self.words.iter().cloned().collect::<Vec<_>>().join("\n");
        text.push('\n');
        io::write_text(&FileAccess::Unrestricted, &home.join(WORDS_FILE), &text).map(|_| ())
    }

    /// Turn checking on or off.
    pub fn set_enabled(&mut self, on: bool) -> Result<(), CmdError> {
        self.settings.enabled = on;
        self.changed();
        self.save()
    }

    /// Use dictionary `name`, or stop using it.
    pub fn toggle(&mut self, name: &str, language: &str) -> Result<(), CmdError> {
        // A list left to the language becomes the user's from the first choice.
        let mut names: Vec<String> = self.loaded.iter().map(|l| l.name.clone()).collect();
        if let Some(i) = names.iter().position(|n| n == name) {
            names.remove(i);
        } else {
            if !found(&self.folders).iter().any(|f| f.name == name) {
                return Err(CmdError::Params(format!("no dictionary named {name}")));
            }
            names.push(name.to_string());
        }
        self.settings.languages = names;
        self.load(language);
        self.save()
    }

    /// The folders changed (a dictionary was downloaded).
    pub fn reload(&mut self, language: &str) {
        self.load(language);
    }

    /// Know `word` from now on.
    pub fn add_word(&mut self, word: &str) -> Result<(), CmdError> {
        if self.words.insert(word.to_string()) {
            self.changed();
            self.save_words()?;
        }
        Ok(())
    }

    /// Forget a word added. Whether it was there.
    pub fn remove_word(&mut self, word: &str) -> Result<bool, CmdError> {
        let was = self.words.remove(word);
        if was {
            self.changed();
            self.save_words()?;
        }
        Ok(was)
    }
}

impl Session {
    /// Check the spelling with the user's dictionaries and keep their choices (the desktop app
    /// and the command line do).
    pub fn remember_spell(&mut self) {
        let home = io::cache_dir();
        self.spell.folders = io::dictionary_dirs(home.as_ref().map(|h| h.join(DICTIONARIES)));
        if let Some(h) = &home {
            let access = FileAccess::Unrestricted;
            let read = |name: &str, max| {
                Some(h.join(name)).filter(|f| io::exists(&access, f)).map(|f| io::read_text(&access, &f, max))
            };
            // An unreadable file: the defaults, and the file is set aside when they are saved.
            let settings = io::read_json(&access, &h.join(SETTINGS_FILE), MAX_SETTINGS_BYTES);
            self.spell.settings = settings.ok().flatten().unwrap_or_default();
            if let Some(Ok(text)) = read(WORDS_FILE, MAX_WORDS_BYTES) {
                self.spell.words = text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
            }
        }
        self.spell.home = home;
        let language = self.spelling_language();
        self.spell.load(&language);
    }

    /// The language dictionaries are first chosen for.
    pub(crate) fn spelling_language(&self) -> String {
        pyrite_i18n::language().code().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dictionary_is_read_in_latin_1_too() {
        assert_eq!(encoding(b"# x\nSET ISO8859-1\nTRY a\n"), "ISO8859-1");
        assert_eq!(encoding(b"TRY a\n"), "UTF-8");
        assert_eq!(decode(vec![b'c', 0xE9], "ISO8859-1").unwrap(), "cé");
        assert_eq!(decode(vec![0xBD, b'u'], "ISO8859-15").unwrap(), "œu");
        assert!(decode(vec![0xE9], "UTF-8").is_err());
        assert!(decode(vec![0xE9], "KOI8-R").is_err());
    }

    #[test]
    fn the_language_finds_its_dictionary() {
        let list: Vec<Found> = ["en_GB", "en_US", "fr-toutesvariantes", "fro", "pt"]
            .map(|n| Found { name: n.into(), aff: n.into() })
            .into();
        let name = |code| for_language(&list, code).map(|f| f.name.as_str());
        assert_eq!(name("fr"), Some("fr-toutesvariantes"), "not `fro`, another language");
        assert_eq!(name("en"), Some("en_GB"));
        assert_eq!(name("pt"), Some("pt"));
        assert_eq!(name("ja"), None);
    }
}
