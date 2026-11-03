//! The user's language (owner's request, 2026-11-03: step 1, French). Pyrite's text is written
//! in English in the code; each other language is a gettext catalog (`locales/<code>.po`, the
//! translators' usual format) keyed by that English text, embedded in the binary. A text
//! without a translation shows in English.
//!
//! The language is the thread's ([`set_language`]): the window and the command line set it
//! on their main thread at startup; other threads (the control channel's, MCP's, tests) stay
//! in English, so agents read stable English text. Nothing here panics: a malformed catalog
//! line is skipped.
//!
//! - [`tr`]: a text; [`trc`]: a text in a context (the same English word, two meanings);
//! - [`trn`]: a text with a count (plural forms, by the language's rule);
//! - [`fill`]: `{name}` placeholders replaced, after the lookup (`fill(tr("Delete {name}?"), …)`).
//!
//! `cargo xtask i18n` checks that every literal passed to these functions has its French entry.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;

/// A language Pyrite speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    En,
    Fr,
}

impl Lang {
    /// Every language, English first.
    pub const ALL: &'static [Lang] = &[Lang::En, Lang::Fr];

    /// Its code (ISO 639-1): `en`, `fr`.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Fr => "fr",
        }
    }

    /// Its name, in itself: `English`, `Français`.
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Fr => "Français",
        }
    }

    /// The language of a code: `fr`.
    pub fn from_code(code: &str) -> Option<Lang> {
        Lang::ALL.iter().copied().find(|l| l.code() == code)
    }

    /// The plural form of a count (an index into a catalog entry's forms).
    fn plural(self, n: u64) -> usize {
        match self {
            // 0 and 1 are singular in French.
            Lang::Fr => usize::from(n > 1),
            Lang::En => usize::from(n != 1),
        }
    }

    fn source(self) -> Option<&'static str> {
        match self {
            Lang::En => None,
            Lang::Fr => Some(include_str!("../locales/fr.po")),
        }
    }
}

/// The language a locale names, if Pyrite speaks it: `fr-FR`, `fr_CA.UTF-8`, `fr` → French.
/// `C` and `POSIX` are English.
pub fn detect(locale: &str) -> Option<Lang> {
    let l = locale.trim();
    if l == "C" || l == "POSIX" || l.starts_with("C.") {
        return Some(Lang::En);
    }
    let code: String = l.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_lowercase();
    Lang::from_code(&code)
}

thread_local! {
    static CURRENT: Cell<Lang> = const { Cell::new(Lang::En) };
}

/// The language of this thread's text from now on.
pub fn set_language(l: Lang) {
    CURRENT.with(|c| c.set(l));
}

/// This thread's language (English unless [`set_language`] said otherwise).
pub fn language() -> Lang {
    CURRENT.with(Cell::get)
}

/// One language's catalog: each entry's translations (one per plural form), by key (the
/// English text, after its context and `\u{4}` when it has one, as gettext does).
#[derive(Debug, Default)]
pub struct Catalog {
    entries: HashMap<String, Vec<String>>,
}

/// Most entries a catalog takes (a hostile file can't take all the memory).
const MAX_ENTRIES: usize = 50_000;

fn key(ctx: Option<&str>, msgid: &str) -> String {
    match ctx {
        Some(c) => format!("{c}\u{4}{msgid}"),
        None => msgid.to_string(),
    }
}

/// A `"…"` of a .po line, unescaped; `None` if it isn't one.
fn quoted(s: &str) -> Option<String> {
    let inner = s.trim().strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    Some(out)
}

#[derive(Default)]
struct Entry {
    ctx: Option<String>,
    id: Option<String>,
    plural: Option<String>,
    strs: Vec<(usize, String)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    None,
    Ctx,
    Id,
    Plural,
    Str(usize),
}

impl Catalog {
    /// A catalog from a .po file's text. Untranslated entries (an empty `msgstr`) and the
    /// header are left out.
    pub fn parse(po: &str) -> Catalog {
        let mut cat = Catalog::default();
        let mut e = Entry::default();
        let mut field = Field::None;
        for line in po.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            // A new entry starts at its context or its msgid, once the last one has a msgstr.
            let starts = line.starts_with("msgctxt ") || line.starts_with("msgid ");
            if starts && !e.strs.is_empty() {
                cat.add(std::mem::take(&mut e));
            }
            let (f, rest) = if let Some(r) = line.strip_prefix("msgctxt ") {
                (Field::Ctx, r)
            } else if let Some(r) = line.strip_prefix("msgid_plural ") {
                (Field::Plural, r)
            } else if let Some(r) = line.strip_prefix("msgid ") {
                (Field::Id, r)
            } else if let Some(r) = line.strip_prefix("msgstr[") {
                let Some((n, r)) = r.split_once(']') else { continue };
                let Ok(n) = n.trim().parse::<usize>() else { continue };
                if n > 8 {
                    continue;
                }
                (Field::Str(n), r)
            } else if let Some(r) = line.strip_prefix("msgstr ") {
                (Field::Str(0), r)
            } else if line.starts_with('"') {
                (field, line)
            } else {
                continue;
            };
            let Some(text) = quoted(rest) else { continue };
            let continued = line.starts_with('"');
            field = f;
            match f {
                Field::None => {}
                Field::Ctx => push(&mut e.ctx, text, continued),
                Field::Id => push(&mut e.id, text, continued),
                Field::Plural => push(&mut e.plural, text, continued),
                Field::Str(n) => match e.strs.iter_mut().find(|(k, _)| *k == n) {
                    Some((_, s)) if continued => s.push_str(&text),
                    Some((_, s)) => *s = text,
                    None => e.strs.push((n, text)),
                },
            }
            if cat.entries.len() >= MAX_ENTRIES {
                break;
            }
        }
        cat.add(e);
        cat
    }

    fn add(&mut self, mut e: Entry) {
        let Some(id) = e.id.take().filter(|id| !id.is_empty()) else { return };
        e.strs.sort_by_key(|(n, _)| *n);
        let forms: Vec<String> = e.strs.into_iter().map(|(_, s)| s).collect();
        if forms.iter().all(String::is_empty) {
            return;
        }
        self.entries.insert(key(e.ctx.as_deref(), &id), forms);
    }

    /// The translation of `msgid` (in `ctx`), plural form `form`.
    pub fn get(&self, ctx: Option<&str>, msgid: &str, form: usize) -> Option<&str> {
        let forms = self.entries.get(&key(ctx, msgid))?;
        forms.get(form).or_else(|| forms.first()).map(String::as_str).filter(|s| !s.is_empty())
    }

    /// Whether `msgid` (in `ctx`) is translated.
    pub fn has(&self, ctx: Option<&str>, msgid: &str) -> bool {
        self.get(ctx, msgid, 0).is_some()
    }

    /// Every key (`ctx\u{4}msgid` with a context).
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn push(slot: &mut Option<String>, text: String, continued: bool) {
    match slot {
        Some(s) if continued => s.push_str(&text),
        _ => *slot = Some(text),
    }
}

/// A language's catalog, parsed once; `None` for English (the code's own text).
pub fn catalog(l: Lang) -> Option<&'static Catalog> {
    static FR: OnceLock<Catalog> = OnceLock::new();
    let cell = match l {
        Lang::En => return None,
        Lang::Fr => &FR,
    };
    Some(cell.get_or_init(|| l.source().map(Catalog::parse).unwrap_or_default()))
}

/// `en` in language `l`, if its catalog has it.
pub fn tr_in(l: Lang, ctx: Option<&str>, en: &str) -> Option<&'static str> {
    catalog(l)?.get(ctx, en, 0)
}

/// `en` in this thread's language (itself when untranslated).
pub fn tr(en: &str) -> &str {
    tr_in(language(), None, en).unwrap_or(en)
}

/// `en` in context `ctx` (the same English, another meaning), in this thread's language.
pub fn trc<'a>(ctx: &str, en: &'a str) -> &'a str {
    tr_in(language(), Some(ctx), en).unwrap_or(en)
}

/// A text with a count, in this thread's language: `one` and `other` are the English forms
/// (`{n}` in them is the count, filled by [`fill`] or by the caller).
pub fn trn<'a>(one: &'a str, other: &'a str, n: u64) -> &'a str {
    let l = language();
    if let Some(s) = catalog(l).and_then(|c| c.get(None, one, l.plural(n))) {
        return s;
    }
    if n == 1 { one } else { other }
}

/// `{name}` placeholders replaced by their values (unknown ones stay as written).
pub fn fill(template: &str, args: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(template.len().saturating_add(16));
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        let (before, after) = rest.split_at(open);
        out.push_str(before);
        let Some(close) = after.find('}') else {
            out.push_str(after);
            return out;
        };
        let name = after.get(1..close).unwrap_or("");
        match args.iter().find(|(k, _)| *k == name) {
            Some((_, v)) => out.push_str(&v.to_string()),
            None => out.push_str(after.get(..=close).unwrap_or("")),
        }
        rest = after.get(close.saturating_add(1)..).unwrap_or("");
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PO: &str = r#"
# A comment
msgid ""
msgstr ""
"Language: fr\n"

msgid "Open"
msgstr "Ouvrir"

msgctxt "noun"
msgid "Open"
msgstr "Ouvert"

msgid "{n} row"
msgid_plural "{n} rows"
msgstr[0] "{n} ligne"
msgstr[1] "{n} lignes"

msgid "Long "
"text"
msgstr "Texte "
"long \"cité\"\n"

msgid "Untranslated"
msgstr ""

msgstr[x] "junk"
msgid "Delete {name}?"
msgstr "Supprimer {name} ?"
"#;

    #[test]
    fn a_catalog_reads_entries_contexts_plurals_and_continuations() {
        let c = Catalog::parse(PO);
        assert_eq!(c.get(None, "Open", 0), Some("Ouvrir"));
        assert_eq!(c.get(Some("noun"), "Open", 0), Some("Ouvert"));
        assert_eq!(c.get(None, "{n} row", 1), Some("{n} lignes"));
        assert_eq!(c.get(None, "Long text", 0), Some("Texte long \"cité\"\n"));
        assert!(!c.has(None, "Untranslated"), "an empty msgstr is no translation");
        assert!(!c.has(None, ""), "the header is no entry");
        assert_eq!(c.get(None, "Delete {name}?", 0), Some("Supprimer {name} ?"));
        assert_eq!(c.len(), 5);
    }

    #[test]
    fn hostile_catalogs_are_read_without_panicking() {
        for junk in [
            "msgid",
            "msgid \"",
            "msgstr[99999999999999999999] \"a\"",
            "\"\\",
            "msgctxt \"a\"\nmsgstr \"b\"",
            "msgid \"a\"\nmsgstr[] \"b\"",
        ] {
            let _ = Catalog::parse(junk);
        }
    }

    #[test]
    fn the_thread_language_picks_the_text_and_falls_back_to_english() {
        assert_eq!(language(), Lang::En);
        assert_eq!(tr("Insert Table"), "Insert Table");
        set_language(Lang::Fr);
        assert_eq!(tr("Insert Table"), "Insérer un tableau");
        assert_eq!(tr("No such text in the catalog"), "No such text in the catalog");
        assert_eq!(trn("{n} word", "{n} words", 0), "{n} mot", "0 is singular in French");
        assert_eq!(trn("{n} word", "{n} words", 2), "{n} mots");
        set_language(Lang::En);
        assert_eq!(trn("{n} word", "{n} words", 0), "{n} words");
        // Another thread starts in English.
        set_language(Lang::Fr);
        let other = std::thread::spawn(|| tr("Insert Table").to_string()).join().unwrap();
        assert_eq!(other, "Insert Table");
        set_language(Lang::En);
    }

    #[test]
    fn locales_name_their_language() {
        assert_eq!(detect("fr_FR.UTF-8"), Some(Lang::Fr));
        assert_eq!(detect("fr-CA"), Some(Lang::Fr));
        assert_eq!(detect("en-US"), Some(Lang::En));
        assert_eq!(detect("C.UTF-8"), Some(Lang::En));
        assert_eq!(detect("de-DE"), None);
        assert_eq!(detect(""), None);
    }

    #[test]
    fn placeholders_are_filled() {
        assert_eq!(fill("Delete {name}? {n} links", &[("name", &"A"), ("n", &3)]), "Delete A? 3 links");
        assert_eq!(fill("{unknown} {", &[]), "{unknown} {");
    }

    #[test]
    fn the_french_catalog_is_well_formed() {
        let fr = catalog(Lang::Fr).unwrap();
        assert!(fr.len() > 100);
        // Every placeholder of an English text is in its French one.
        let po = Lang::Fr.source().unwrap();
        let mut id = String::new();
        for line in po.lines() {
            if let Some(r) = line.strip_prefix("msgid ") {
                id = quoted(r).unwrap_or_default();
            }
            if let Some(r) = line.strip_prefix("msgstr ") {
                let s = quoted(r).unwrap_or_default();
                let mut rest = id.as_str();
                while let Some(o) = rest.find('{') {
                    let tail = rest.get(o..).unwrap_or("");
                    let Some(c) = tail.find('}') else { break };
                    let ph = tail.get(..=c).unwrap_or("");
                    assert!(s.is_empty() || s.contains(ph), "{id:?}: {s:?} lacks {ph}");
                    rest = tail.get(c + 1..).unwrap_or("");
                }
            }
        }
    }
}
