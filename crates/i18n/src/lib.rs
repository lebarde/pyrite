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

#![warn(missing_docs)]

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;

/// How a language picks a plural form for a count (CLDR's rules for whole numbers). The
/// forms of a catalog entry come in the order each rule names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rule {
    /// No plural (Chinese, Japanese, Korean, Vietnamese, Indonesian, Malay).
    Single,
    /// one (1), other.
    One,
    /// one (0 and 1), other: French, Portuguese (Brazil's), Armenian.
    ZeroOne,
    /// one (ends in 1, not 11), other: Icelandic, Macedonian.
    EndsOne,
    /// one (ends in 1, not 11), few (ends in 2–4, not 12–14), many: Russian, Ukrainian,
    /// Belarusian, Serbian, Croatian, Bosnian.
    EastSlavic,
    /// one (1), few (ends in 2–4, not 12–14), many: Polish.
    Polish,
    /// one (1), few (2–4), other: Czech, Slovak.
    Czech,
    /// one (ends in 01), two (02), few (03–04), other: Slovenian.
    Slovenian,
    /// one (ends in 1, not 11–19), few (ends in 2–9, not 11–19), other: Lithuanian.
    Lithuanian,
    /// zero (ends in 0, or 11–19), one (ends in 1, not 11), other: Latvian.
    Latvian,
    /// one (1), few (0, or ends in 01–19 but not 1), other: Romanian.
    Romanian,
    /// one (1), two (2), few (3–6), many (7–10), other: Irish.
    Irish,
    /// zero, one, two, few (3), many (6), other: Welsh.
    Welsh,
    /// one (1), few (0, or ends in 02–10), many (ends in 11–19), other: Maltese.
    Maltese,
    /// one (not ending in 4, 6 or 9), other: Filipino.
    Filipino,
    /// zero (0), one (1), two (2), few (ends in 03–10), many (ends in 11–99), other: Arabic.
    Arabic,
    /// one (1), two (2), other: Hebrew.
    Hebrew,
}

impl Rule {
    #[allow(clippy::too_many_lines, reason = "one arm per family of languages")]
    fn form(self, n: u64) -> usize {
        let (n10, n100) = (n % 10, n % 100);
        let teen = (11..=19).contains(&n100);
        match self {
            Rule::Single => 0,
            Rule::One => usize::from(n != 1),
            Rule::ZeroOne => usize::from(n > 1),
            Rule::EndsOne => usize::from(!(n10 == 1 && n100 != 11)),
            Rule::EastSlavic => {
                if n10 == 1 && n100 != 11 {
                    0
                } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
                    1
                } else {
                    2
                }
            }
            Rule::Polish => {
                if n == 1 {
                    0
                } else if (2..=4).contains(&n10) && !(12..=14).contains(&n100) {
                    1
                } else {
                    2
                }
            }
            Rule::Czech => match n {
                1 => 0,
                2..=4 => 1,
                _ => 2,
            },
            Rule::Slovenian => match n100 {
                1 => 0,
                2 => 1,
                3 | 4 => 2,
                _ => 3,
            },
            Rule::Lithuanian => {
                if n10 == 1 && !teen {
                    0
                } else if n10 >= 2 && !teen {
                    1
                } else {
                    2
                }
            }
            Rule::Latvian => {
                if n10 == 0 || teen {
                    0
                } else if n10 == 1 && n100 != 11 {
                    1
                } else {
                    2
                }
            }
            Rule::Romanian => {
                if n == 1 {
                    0
                } else if n == 0 || (1..=19).contains(&n100) {
                    1
                } else {
                    2
                }
            }
            Rule::Irish => match n {
                1 => 0,
                2 => 1,
                3..=6 => 2,
                7..=10 => 3,
                _ => 4,
            },
            Rule::Welsh => match n {
                0 => 0,
                1 => 1,
                2 => 2,
                3 => 3,
                6 => 4,
                _ => 5,
            },
            Rule::Maltese => {
                if n == 1 {
                    0
                } else if n == 0 || (2..=10).contains(&n100) {
                    1
                } else if teen {
                    2
                } else {
                    3
                }
            }
            Rule::Filipino => usize::from(matches!(n10, 4 | 6 | 9)),
            Rule::Arabic => match (n, n100) {
                (0, _) => 0,
                (1, _) => 1,
                (2, _) => 2,
                (_, 3..=10) => 3,
                (_, 11..=99) => 4,
                _ => 5,
            },
            Rule::Hebrew => match n {
                1 => 0,
                2 => 1,
                _ => 2,
            },
        }
    }

    /// How many forms an entry of the rule has.
    pub fn forms(self) -> usize {
        match self {
            Rule::Single => 1,
            Rule::One | Rule::ZeroOne | Rule::EndsOne | Rule::Filipino => 2,
            Rule::EastSlavic
            | Rule::Polish
            | Rule::Czech
            | Rule::Lithuanian
            | Rule::Latvian
            | Rule::Romanian
            | Rule::Hebrew => 3,
            Rule::Slovenian | Rule::Maltese => 4,
            Rule::Irish => 5,
            Rule::Welsh | Rule::Arabic => 6,
        }
    }
}

/// Every language but English: its variant, its code (the catalog's file name), its name in
/// itself, its plural rule, and whether the bundled fonts draw it (`false`: the window looks
/// for the system's fonts, see `pyrite_engine::io::script_fonts`).
macro_rules! languages {
    ($( $v:ident = $code:literal, $name:literal, $rule:ident, $bundled:literal; )*) => {
        /// A language Pyrite speaks.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
        pub enum Lang {
            #[default]
            /// English, the language of the source: its texts are the keys of the catalogs.
            En,
            $( #[doc = $name] $v, )*
        }

        impl Lang {
            /// Every language, English first.
            pub const ALL: &'static [Lang] = &[Lang::En, $( Lang::$v, )*];

            /// Its code (BCP 47): `en`, `fr`, `zh-Hans`.
            pub fn code(self) -> &'static str {
                match self { Lang::En => "en", $( Lang::$v => $code, )* }
            }

            /// Its name, in itself: `English`, `Français`, `日本語`.
            pub fn name(self) -> &'static str {
                match self { Lang::En => "English", $( Lang::$v => $name, )* }
            }

            fn rule(self) -> Rule {
                match self { Lang::En => Rule::One, $( Lang::$v => Rule::$rule, )* }
            }

            /// Whether Pyrite's bundled fonts draw it (Liberation: Latin, Greek, Cyrillic, Hebrew; Noto
            /// Sans Arabic: Arabic).
            pub fn bundled_fonts(self) -> bool {
                match self { Lang::En => true, $( Lang::$v => $bundled, )* }
            }

            fn source(self) -> Option<&'static str> {
                match self {
                    Lang::En => None,
                    $( Lang::$v => Some(include_str!(concat!("../locales/", $code, ".po"))), )*
                }
            }
        }
    };
}

languages! {
    Fr = "fr", "Français", ZeroOne, true;
    Es = "es", "Español", One, true;
    Pt = "pt", "Português", ZeroOne, true;
    De = "de", "Deutsch", One, true;
    It = "it", "Italiano", One, true;
    Nl = "nl", "Nederlands", One, true;
    Sv = "sv", "Svenska", One, true;
    Da = "da", "Dansk", One, true;
    Nb = "nb", "Norsk bokmål", One, true;
    Fi = "fi", "Suomi", One, true;
    Is = "is", "Íslenska", EndsOne, true;
    Pl = "pl", "Polski", Polish, true;
    Cs = "cs", "Čeština", Czech, true;
    Sk = "sk", "Slovenčina", Czech, true;
    Sl = "sl", "Slovenščina", Slovenian, true;
    Hr = "hr", "Hrvatski", EastSlavic, true;
    Bs = "bs", "Bosanski", EastSlavic, true;
    Sr = "sr", "Српски", EastSlavic, true;
    Mk = "mk", "Македонски", EndsOne, true;
    Bg = "bg", "Български", One, true;
    Ru = "ru", "Русский", EastSlavic, true;
    Uk = "uk", "Українська", EastSlavic, true;
    Be = "be", "Беларуская", EastSlavic, true;
    Ro = "ro", "Română", Romanian, true;
    Hu = "hu", "Magyar", One, true;
    El = "el", "Ελληνικά", One, true;
    Sq = "sq", "Shqip", One, true;
    Et = "et", "Eesti", One, true;
    Lv = "lv", "Latviešu", Latvian, true;
    Lt = "lt", "Lietuvių", Lithuanian, true;
    Mt = "mt", "Malti", Maltese, true;
    Ga = "ga", "Gaeilge", Irish, true;
    Cy = "cy", "Cymraeg", Welsh, true;
    Ca = "ca", "Català", One, true;
    Eu = "eu", "Euskara", One, true;
    Gl = "gl", "Galego", One, true;
    Lb = "lb", "Lëtzebuergesch", One, true;
    Tr = "tr", "Türkçe", One, true;
    Az = "az", "Azərbaycan", One, true;
    Hy = "hy", "Հայերեն", ZeroOne, false;
    Ka = "ka", "ქართული", One, false;
    Kk = "kk", "Қазақ", One, true;
    ZhHans = "zh-Hans", "简体中文", Single, false;
    ZhHant = "zh-Hant", "繁體中文", Single, false;
    Ja = "ja", "日本語", Single, false;
    Ko = "ko", "한국어", Single, false;
    Vi = "vi", "Tiếng Việt", Single, true;
    Id = "id", "Bahasa Indonesia", Single, true;
    Ms = "ms", "Bahasa Melayu", Single, true;
    Fil = "fil", "Filipino", Filipino, true;
    Ar = "ar", "العربية", Arabic, true;
    He = "he", "עברית", Hebrew, true;
}

impl Lang {
    /// The language of a code: `fr`, `zh-Hans`.
    pub fn from_code(code: &str) -> Option<Lang> {
        Lang::ALL.iter().copied().find(|l| l.code().eq_ignore_ascii_case(code))
    }

    /// The plural form of a count (an index into a catalog entry's forms).
    fn plural(self, n: u64) -> usize {
        self.rule().form(n)
    }

    /// Whether it is written right to left (Arabic, Hebrew): the window shows its text from the
    /// right.
    pub fn rtl(self) -> bool {
        matches!(self, Lang::Ar | Lang::He)
    }

    /// How many plural forms its catalog's entries have.
    pub fn plural_forms(self) -> usize {
        self.rule().forms()
    }
}

/// The language a locale names, if Pyrite speaks it: `fr-FR`, `fr_CA.UTF-8`, `fr` → French;
/// `zh_TW`, `zh-HK`, `zh-Hant` → Traditional Chinese, other `zh` → Simplified; `no` and `nn`
/// → Norwegian Bokmål; `tl` → Filipino; `iw` (its old code) → Hebrew. `C` and `POSIX` are English.
pub fn detect(locale: &str) -> Option<Lang> {
    let l = locale.trim();
    if l == "C" || l == "POSIX" || l.starts_with("C.") {
        return Some(Lang::En);
    }
    let code: String = l.chars().take_while(|c| c.is_ascii_alphabetic()).collect::<String>().to_ascii_lowercase();
    let rest = l.get(code.len()..).unwrap_or("").to_ascii_lowercase();
    match code.as_str() {
        "zh" => {
            let traditional = ["tw", "hk", "mo", "hant"].iter().any(|r| rest.contains(r));
            Some(if traditional { Lang::ZhHant } else { Lang::ZhHans })
        }
        "no" | "nn" => Some(Lang::Nb),
        "iw" => Some(Lang::He),
        "tl" => Some(Lang::Fil),
        _ => Lang::from_code(&code),
    }
}

thread_local! {
    static CURRENT: Cell<Lang> = const { Cell::new(Lang::En) };
    /// The texts asked for that the language's catalog lacks, while [`record_misses`] keeps
    /// them (a test's walk through the window).
    static MISSED: RefCell<Option<BTreeSet<String>>> = const { RefCell::new(None) };
}

/// Keep, on this thread, the texts asked for in a language whose catalog lacks them: a test
/// walks the window in that language and reads them with [`misses`]. The gate (`cargo xtask
/// i18n`) sees only the texts written as `tr("…")`; this sees those that reach `tr` from a
/// list or a description too.
pub fn record_misses() {
    MISSED.with(|m| *m.borrow_mut() = Some(BTreeSet::new()));
}

/// The texts missed since [`record_misses`].
pub fn misses() -> BTreeSet<String> {
    MISSED.with(|m| m.borrow().clone().unwrap_or_default())
}

/// A text the catalog of `l` lacks, kept while recording (English has no catalog to lack).
fn missed(l: Lang, ctx: Option<&str>, en: &str) {
    if l == Lang::En || en.is_empty() {
        return;
    }
    MISSED.with(|m| {
        if let Some(set) = m.borrow_mut().as_mut() {
            set.insert(key(ctx, en));
        }
    });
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

    /// How many texts the catalog holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether it holds none.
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
    static CATALOGS: [OnceLock<Catalog>; 64] = [const { OnceLock::new() }; 64];
    let src = l.source()?;
    let cell = CATALOGS.get(l as usize)?;
    Some(cell.get_or_init(|| Catalog::parse(src)))
}

/// `en` in language `l`, if its catalog has it.
pub fn tr_in(l: Lang, ctx: Option<&str>, en: &str) -> Option<&'static str> {
    catalog(l)?.get(ctx, en, 0)
}

/// `en` in this thread's language (itself when untranslated).
pub fn tr(en: &str) -> &str {
    let l = language();
    tr_in(l, None, en).unwrap_or_else(|| {
        missed(l, None, en);
        en
    })
}

/// `en` in context `ctx` (the same English, another meaning), in this thread's language.
pub fn trc<'a>(ctx: &str, en: &'a str) -> &'a str {
    let l = language();
    tr_in(l, Some(ctx), en).unwrap_or_else(|| {
        missed(l, Some(ctx), en);
        en
    })
}

/// A text with a count, in this thread's language: `one` and `other` are the English forms
/// (`{n}` in them is the count, filled by [`fill`] or by the caller).
pub fn trn<'a>(one: &'a str, other: &'a str, n: u64) -> &'a str {
    let l = language();
    if let Some(s) = catalog(l).and_then(|c| c.get(None, one, l.plural(n))) {
        return s;
    }
    missed(l, None, one);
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

    /// While recording, a text a language lacks is kept (in its context), one it has isn't,
    /// and English lacks nothing.
    #[test]
    fn the_texts_a_language_lacks_are_kept_while_recording() {
        set_language(Lang::Fr);
        let _ = tr("Not kept: not recording yet");
        record_misses();
        let _ = tr("Open");
        let _ = tr("A text no catalog has");
        let _ = trc("key", "F4");
        set_language(Lang::En);
        let _ = tr("Another text no catalog has");
        let kept = misses();
        assert_eq!(kept.into_iter().collect::<Vec<_>>(), ["A text no catalog has", "key\u{4}F4"]);
    }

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
        // A base card's property and value: French puts a space before the colon.
        assert_eq!(
            fill(tr("{property}: {value}"), &[("property", &"Époque"), ("value", &"Baroque")]),
            "Époque : Baroque"
        );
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
        assert_eq!(detect("ru-RU"), Some(Lang::Ru));
        assert_eq!(detect("ar-EG"), Some(Lang::Ar));
        assert_eq!(detect("fa-IR"), None, "Persian: not yet");
        assert_eq!(detect("zh_CN.UTF-8"), Some(Lang::ZhHans));
        assert_eq!(detect("zh-Hans-SG"), Some(Lang::ZhHans));
        assert_eq!(detect("zh_TW"), Some(Lang::ZhHant));
        assert_eq!(detect("zh-Hant-HK"), Some(Lang::ZhHant));
        assert_eq!(detect("nn_NO"), Some(Lang::Nb));
        assert_eq!(detect("tl-PH"), Some(Lang::Fil));
        assert_eq!(detect("ja_JP.UTF-8"), Some(Lang::Ja));
        assert_eq!(detect(""), None);
    }

    #[test]
    fn placeholders_are_filled() {
        assert_eq!(fill("Delete {name}? {n} links", &[("name", &"A"), ("n", &3)]), "Delete A? 3 links");
        assert_eq!(fill("{unknown} {", &[]), "{unknown} {");
    }

    #[test]
    fn plural_rules_follow_cldr() {
        let forms = |l: Lang, ns: &[u64]| ns.iter().map(|n| l.plural(*n)).collect::<Vec<_>>();
        assert_eq!(forms(Lang::Ru, &[1, 2, 5, 11, 21, 22, 25, 112, 104]), [0, 1, 2, 2, 0, 1, 2, 2, 1]);
        assert_eq!(forms(Lang::Pl, &[1, 2, 5, 21, 22, 12]), [0, 1, 2, 2, 1, 2]);
        assert_eq!(forms(Lang::Cs, &[1, 3, 5]), [0, 1, 2]);
        assert_eq!(forms(Lang::Sl, &[1, 2, 3, 5, 101]), [0, 1, 2, 3, 0]);
        assert_eq!(forms(Lang::Lt, &[1, 2, 10, 11, 21]), [0, 1, 2, 2, 0]);
        assert_eq!(forms(Lang::Lv, &[0, 1, 2, 11, 21]), [0, 1, 2, 0, 1]);
        assert_eq!(forms(Lang::Ro, &[1, 2, 19, 20, 101]), [0, 1, 1, 2, 1]);
        assert_eq!(forms(Lang::Ga, &[1, 2, 4, 8, 11]), [0, 1, 2, 3, 4]);
        assert_eq!(forms(Lang::Cy, &[0, 1, 2, 3, 6, 4]), [0, 1, 2, 3, 4, 5]);
        assert_eq!(forms(Lang::Mt, &[1, 0, 5, 15, 20]), [0, 1, 1, 2, 3]);
        assert_eq!(forms(Lang::Is, &[1, 11, 21, 2]), [0, 1, 0, 1]);
        assert_eq!(forms(Lang::Ja, &[0, 1, 9]), [0, 0, 0]);
        assert_eq!(forms(Lang::Fil, &[1, 4, 6, 9, 10]), [0, 1, 1, 1, 0]);
        assert_eq!(forms(Lang::Ar, &[0, 1, 2, 3, 10, 11, 99, 100, 102, 103, 111]), [0, 1, 2, 3, 3, 4, 4, 5, 5, 3, 4]);
        assert_eq!(forms(Lang::He, &[1, 2, 3, 10, 20]), [0, 1, 2, 2, 2]);
        for l in Lang::ALL {
            for n in 0..200 {
                assert!(l.plural(n) < l.plural_forms(), "{}: {n}", l.code());
            }
        }
    }

    #[test]
    fn plural_forms_follow_each_language() {
        assert_eq!((Lang::Pt.plural(0), Lang::Pt.plural(1), Lang::Pt.plural(2)), (0, 0, 1));
        assert_eq!((Lang::De.plural(0), Lang::De.plural(1), Lang::De.plural(2)), (1, 0, 1));
        assert_eq!(detect("de_DE.UTF-8"), Some(Lang::De));
        assert_eq!(detect("he_IL.UTF-8"), Some(Lang::He));
        assert_eq!(detect("iw_IL"), Some(Lang::He));
        assert_eq!(detect("ar_EG.UTF-8"), Some(Lang::Ar));
        assert!(Lang::Ar.rtl() && Lang::He.rtl() && !Lang::Fr.rtl());
        assert_eq!(detect("pt-BR"), Some(Lang::Pt));
        assert_eq!(detect("es_MX"), Some(Lang::Es));
        assert_eq!(detect("it-IT"), Some(Lang::It));
    }

    #[test]
    fn every_catalog_has_the_french_ones_entries() {
        // French is the reference: every other catalog translates the same texts.
        // The command lines' help (a key starting `usage`) is translated for the first five
        // only: the others show it in English.
        let fr: std::collections::BTreeSet<&str> =
            catalog(Lang::Fr).unwrap().keys().filter(|k| !k.starts_with("usage")).collect();
        for l in Lang::ALL.iter().copied().filter(|l| !matches!(l, Lang::En | Lang::Fr)) {
            let c: std::collections::BTreeSet<&str> = catalog(l).unwrap().keys().collect();
            let missing: Vec<_> = fr.difference(&c).collect();
            assert!(missing.is_empty(), "{}: {} missing, such as {:?}", l.code(), missing.len(), missing.first());
            // Each entry with a count has the language's number of forms.
            for k in catalog(l).unwrap().keys() {
                let n = catalog(l).unwrap().entries.get(k).map_or(0, Vec::len);
                if catalog(Lang::Fr).unwrap().entries.get(k).is_some_and(|f| f.len() > 1) {
                    assert_eq!(n, l.plural_forms(), "{}: {k:?}", l.code());
                }
            }
        }
    }

    #[test]
    fn the_catalogs_are_well_formed() {
        for l in Lang::ALL.iter().copied().filter(|l| *l != Lang::En) {
            well_formed(l);
        }
    }

    fn well_formed(l: Lang) {
        let fr = catalog(l).unwrap();
        assert!(fr.len() > 100);
        // Every placeholder of an English text is in its translation.
        let po = l.source().unwrap();
        let mut id = String::new();
        for line in po.lines() {
            if let Some(r) = line.strip_prefix("msgid ") {
                id = quoted(r).unwrap_or_default();
            }
            if let Some(r) = line
                .strip_prefix("msgstr ")
                .or_else(|| line.strip_prefix("msgstr[").and_then(|r| r.split_once(' ')).map(|(_, r)| r))
            {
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
