//! The names the code's comments cite (a test that guards what is said, a command, a function),
//! kept true: each exists. Part of `cargo xtask docs`.
//!
//! `cargo doc` checks the links in brackets, but a test isn't in the documentation, a private
//! comment isn't read by it, and a name in `code` is only text. Yet « guarded by this test » is
//! the sentence one trusts most, and the first to become false when the test is renamed.
//!
//! What is checked is what can't be a word of English: a name with a `_`, a path with `::`, a
//! command's id. The others are left to the reader.

use std::collections::HashSet;
use std::path::Path;

/// Names of other programs' (Android, macOS, X11, Cargo, a dependency) and of examples.
const FOREIGN: &[&str] = &[
    "ACTION_SEND",
    "CARGO_TARGET_DIR",
    "DECELERATION_RATE",
    "Rel_U",
    "UNITS_PER_EM",
    "_NET_WM_STATE",
    "_x",
    "bottom_right_corner",
    "dispatch_get_main_queue",
    "fetch_update",
    "h_double_arrow",
    "sb_h_double_arrow",
    "size_hor",
    "try_update",
];

/// The words of a text: letters, digits and `_`.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty())
}

/// A comment's names in `code`, with their lines. A comment is read whole: a code may go on to
/// the next line. What is between two fences is an example.
fn cited(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let (mut inside, mut fenced, mut code) = (false, false, String::new());
    for (n, line) in text.lines().enumerate() {
        let Some(comment) = line.trim_start().strip_prefix("//") else {
            (inside, fenced) = (false, false);
            code.clear();
            continue;
        };
        let comment = comment.trim_start_matches(['/', '!']).trim();
        // (A fence spoken of within a sentence is written in four backticks: not one that opens.)
        if comment.starts_with("```") && !comment.trim_start_matches('`').contains('`') {
            fenced = !fenced;
            continue;
        }
        if fenced || comment.contains("```") {
            continue;
        }
        for (i, part) in comment.split('`').enumerate() {
            if i > 0 {
                if inside {
                    out.push((n + 1, std::mem::take(&mut code)));
                }
                inside = !inside;
            }
            if inside {
                code.push_str(part);
            }
        }
        if comment.is_empty() {
            inside = false;
            code.clear();
        }
    }
    out
}

/// The part of a cited code that must be in the sources, if it is a name that can be checked.
/// `areas`: the first halves of the commands' ids.
fn checkable<'a>(code: &'a str, areas: &HashSet<&str>) -> Option<&'a str> {
    let code = code.strip_suffix("()").unwrap_or(code);
    let is_name = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if let Some((area, name)) = code.split_once('.') {
        // (`file.name` is also what a base calls a file's name: a command's has a capital.)
        let command = areas.contains(area) && is_name(name) && name.contains(|c: char| c.is_ascii_uppercase());
        return command.then_some(code);
    }
    let last = code.rsplit("::").next().filter(|_| code.split("::").all(is_name))?;
    (code.contains("::") || code.contains('_')).then_some(last)
}

/// A text's strings that look like a command's id (`file.save`).
fn ids(text: &str) -> impl Iterator<Item = &str> {
    text.split('"').filter(|s| {
        s.split_once('.').is_some_and(|(area, name)| {
            [area, name].iter().all(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphabetic() || c == '.'))
        })
    })
}

/// What the comments of the Rust sources under `root` name that isn't there.
pub fn problems(root: &Path) -> Vec<String> {
    let mut paths = Vec::new();
    for dir in ["crates", "apps", "xtask/src"] {
        crate::i18n::rust_files(&root.join(dir), &mut paths);
    }
    paths.sort();
    let texts: Vec<(String, String)> = paths
        .iter()
        .filter_map(|p| Some((p.strip_prefix(root).ok()?.display().to_string(), std::fs::read_to_string(p).ok()?)))
        .collect();
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default();
    wrong(&texts, &manifest)
}

fn wrong(texts: &[(String, String)], manifest: &str) -> Vec<String> {
    let code: Vec<String> = texts.iter().map(|(_, t)| crate::visits::without_comments(t)).collect();
    let known: HashSet<&str> =
        code.iter().flat_map(|t| words(t)).chain(words(manifest)).chain(FOREIGN.iter().copied()).collect();
    let commands: HashSet<&str> = code.iter().flat_map(|t| ids(t)).collect();
    let areas: HashSet<&str> = commands.iter().filter_map(|id| id.split_once('.')).map(|(area, _)| area).collect();
    let mut out = Vec::new();
    for (file, text) in texts {
        for (line, name) in cited(text) {
            let Some(looked_for) = checkable(&name, &areas) else { continue };
            if !known.contains(looked_for) && !commands.contains(looked_for) {
                out.push(format!("{file}:{line}: a comment names `{name}`, which isn't in the code"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_naming_what_is_gone_is_found() {
        let text = [
            "//! Guarded by `a_test_there`, not by `a_test_gone`.",
            "/// Runs `file.saveAll`, `file.shutAll` or `file.name`; `App::act`, `App::rest`, `a word`.",
            "/// ```text",
            "/// `not_read` in an example",
            "/// ```",
            "/// A ```` ```rust ```` fence spoken of.",
            "/// A code that `goes_on",
            "/// _here` is read whole.",
            "fn a_test_there() {} // a_test_gone",
            "struct App; fn act() { run(\"file.saveAll\"); }",
        ]
        .join("\n");
        let found = wrong(&[("a.rs".into(), text)], "[lints]\n");
        let named = |l: usize, n: &str| format!("a.rs:{l}: a comment names `{n}`, which isn't in the code");
        assert_eq!(
            found,
            [named(1, "a_test_gone"), named(2, "file.shutAll"), named(2, "App::rest"), named(8, "goes_on_here"),]
        );
    }
}
