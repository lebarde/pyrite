//! `cargo xtask i18n`: every text the code hands to the translation functions
//! (`tr("…")`, `trc("ctx", "…")`, `trn("one", "other", n)`) has its entry in each catalog
//! (`crates/i18n/locales/*.po`). The texts that come from data (command labels, settings,
//! hints) are checked by the engine's test `every_text_the_window_shows_is_translated`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// A Rust string literal starting at `s` (just after its opening quote): its text and length.
fn literal(s: &str) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, i + 1)),
            '\\' => match chars.next().map(|(_, c)| c) {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('\n') => {
                    // A continued line: its leading spaces are dropped.
                    let rest: String = chars.clone().map(|(_, c)| c).take_while(|c| c.is_whitespace()).collect();
                    for _ in rest.chars() {
                        chars.next();
                    }
                }
                Some(c) => out.push(c),
                None => return None,
            },
            c => out.push(c),
        }
    }
    None
}

/// The literals passed to `name(` in `src`, with their context for `trc`.
fn calls(src: &str, name: &str, with_ctx: bool) -> Vec<(Option<String>, String)> {
    let mut out = Vec::new();
    let pat = format!("{name}(");
    let mut at = 0;
    while let Some(found) = src.get(at..).and_then(|r| r.find(&pat)) {
        let start = at + found;
        at = start + pat.len();
        let before = src.get(..start).and_then(|b| b.chars().last());
        if before.is_some_and(|c| {
            c.is_alphanumeric() || c == '_' || c == ':' && !src.get(..start).is_some_and(|b| b.ends_with("i18n::"))
        }) {
            continue;
        }
        let rest = src.get(at..).unwrap_or("").trim_start();
        let Some(first) = rest.strip_prefix('"').and_then(literal) else { continue };
        if with_ctx {
            let after = rest.get(first.1 + 1..).unwrap_or("").trim_start();
            let Some(second) =
                after.strip_prefix(',').map(str::trim_start).and_then(|a| a.strip_prefix('"')).and_then(literal)
            else {
                continue;
            };
            out.push((Some(first.0), second.0));
        } else {
            out.push((None, first.0));
        }
    }
    out
}

/// The keys of a .po file (`ctx\u{4}msgid` with a context) that have a translation.
fn catalog(po: &str) -> BTreeSet<String> {
    // The same reading as `pyrite_i18n::Catalog::parse`, kept simple: entries are separated by
    // blank lines in Pyrite's catalogs.
    let mut keys = BTreeSet::new();
    for block in po.split("\n\n") {
        let mut ctx: Option<String> = None;
        let mut id = String::new();
        let mut translated = false;
        let mut field = "";
        for line in block.lines().map(str::trim) {
            let (f, rest) = if let Some(r) = line.strip_prefix("msgctxt ") {
                ("ctx", r)
            } else if let Some(r) = line.strip_prefix("msgid_plural ") {
                ("plural", r)
            } else if let Some(r) = line.strip_prefix("msgid ") {
                ("id", r)
            } else if line.starts_with("msgstr") {
                ("str", line.split_once(' ').map_or("", |(_, r)| r))
            } else if line.starts_with('"') {
                (field, line)
            } else {
                continue;
            };
            field = f;
            let text = rest.trim().strip_prefix('"').and_then(literal).map(|(t, _)| t).unwrap_or_default();
            match f {
                "ctx" => ctx = Some(ctx.take().unwrap_or_default() + &text),
                "id" => id.push_str(&text),
                "str" => translated |= !text.is_empty(),
                _ => {}
            }
        }
        if translated && !id.is_empty() {
            keys.insert(match ctx {
                Some(c) => format!("{c}\u{4}{id}"),
                None => id,
            });
        }
    }
    keys
}

pub fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

pub fn run(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    rust_files(&root.join("crates"), &mut files);
    rust_files(&root.join("apps"), &mut files);
    // The i18n crate's own tests use texts of their own.
    files.retain(|f| !f.starts_with(root.join("crates/i18n")));
    // Tests name texts of their own.
    files.retain(|f| {
        let tests = |c: &std::path::Component| c.as_os_str().to_str().is_some_and(|n| n.starts_with("tests"));
        !f.components().any(|c| tests(&c)) && f.file_name().is_none_or(|n| n != "tests.rs" && n != "bench.rs")
    });
    let mut wanted: BTreeSet<(Option<String>, String, String)> = BTreeSet::new();
    for f in &files {
        let Ok(src) = std::fs::read_to_string(f) else { continue };
        let at = f.strip_prefix(root).unwrap_or(f).display().to_string();
        for (ctx, id) in calls(&src, "tr", false).into_iter().chain(calls(&src, "trn", false)) {
            wanted.insert((ctx, id, at.clone()));
        }
        for (ctx, id) in calls(&src, "trc", true) {
            wanted.insert((ctx, id, at.clone()));
        }
    }
    let locales = root.join("crates/i18n/locales");
    let mut problems = Vec::new();
    let rd = std::fs::read_dir(&locales).map_err(|e| format!("{}: {e}", locales.display()))?;
    for e in rd.flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "po") {
            continue;
        }
        let po = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let keys = catalog(&po);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        for (ctx, id, at) in &wanted {
            let key = match ctx {
                Some(c) => format!("{c}\u{4}{id}"),
                None => id.clone(),
            };
            if !keys.contains(&key) {
                problems.push(format!("{name}: no translation of {id:?} ({at})"));
            }
        }
    }
    println!("i18n: {} texts in the code, checked in every catalog", wanted.len());
    if problems.is_empty() { Ok(()) } else { Err(format!("{} missing:\n  {}", problems.len(), problems.join("\n  "))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_and_catalogs_are_read() {
        let src =
            r#"x(tr("A \"b\"")); attr(tr2("no")); pyrite_i18n::tr("C"); trc("ctx", "D"); trn("{n} e", "{n} es", 2)"#;
        let got: Vec<_> = calls(src, "tr", false).into_iter().map(|(_, t)| t).collect();
        assert_eq!(got, vec!["A \"b\"", "C"]);
        assert_eq!(calls(src, "trc", true), vec![(Some("ctx".into()), "D".into())]);
        assert_eq!(calls(src, "trn", false), vec![(None, "{n} e".into())]);
        let po = "msgid \"A\"\nmsgstr \"a\"\n\nmsgctxt \"c\"\nmsgid \"B\"\nmsgstr \"\"\n\nmsgid \"\"\n\"Long\"\nmsgstr \"l\"\n";
        let keys = catalog(po);
        assert!(keys.contains("A") && keys.contains("Long") && !keys.contains("c\u{4}B"));
    }
}
