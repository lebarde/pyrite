//! The visits of the code (`docs/code`, a vault), kept true: what they name exists, what they
//! quote is still there. Part of `cargo xtask docs`.
//!
//! - **An excerpt**, a fence opened by ```` ```rust crates/… ```` (or `css`): its lines are in that file, in
//!   that order (a line `…` skips some). A fence that names no file is an example, not checked.
//! - **A name in `code`**: a function, a type (`App::act`), a test, a command (`file.open`) or a
//!   path is found in the repository.
//! - **A link to the repository on GitHub**: the file exists, and defines the name it is under.
//!   (A visit links to the code this way: a relative link out of the vault opens nothing in it.)
//! - **Every page is there in both languages**, and cites the same code in both.

use std::collections::BTreeSet;
use std::path::Path;

/// The vault of the visits, from the repository's root.
pub const VAULT: &str = "docs/code";
/// A file of the repository on GitHub.
const BLOB: &str = "https://github.com/lebarde/pyrite/blob/main/";

/// The Rust sources, comments left out: a name only a comment remembers doesn't exist.
pub struct Sources {
    files: Vec<(String, String)>,
    /// The lints and the dependencies are named there.
    manifest: String,
}

impl Sources {
    pub fn read(root: &Path) -> Sources {
        let mut paths = Vec::new();
        for dir in ["crates", "apps", "xtask/src"] {
            crate::i18n::rust_files(&root.join(dir), &mut paths);
        }
        paths.sort();
        let read = |p: &std::path::PathBuf| {
            let rel = p.strip_prefix(root).ok()?.to_string_lossy().replace('\\', "/");
            Some((rel, without_comments(&std::fs::read_to_string(p).ok()?)))
        };
        let manifest = std::fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default();
        Sources { files: paths.iter().filter_map(read).collect(), manifest }
    }

    fn any(&self, holds: impl Fn(&str) -> bool) -> bool {
        self.files.iter().any(|(_, text)| holds(text))
    }

    /// What is wrong with a name in `code`, if it is one that can be checked.
    fn wrong(&self, root: &Path, code: &str) -> Option<String> {
        let is_word = |w: &str| {
            w.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        };
        if code.contains('/')
            && !code.contains(' ')
            && ["crates/", "docs/", "apps/"].iter().any(|d| code.starts_with(d))
        {
            return (!root.join(code).exists()).then(|| format!("no file `{code}`"));
        }
        if let Some((area, name)) = code.split_once('.').filter(|(a, n)| is_word(a) && is_word(n)) {
            if ["rs", "md", "toml", "css"].contains(&name) {
                let named = format!("/{area}.{name}");
                return (name == "rs" && !self.files.iter().any(|(path, _)| path.ends_with(&named)))
                    .then(|| format!("no file `{code}`"));
            }
            let quoted = format!("\"{code}\"");
            return (!self.any(|t| t.contains(&quoted))).then(|| format!("no command `{code}`"));
        }
        let words: Vec<&str> = code.trim_end_matches("()").split("::").collect();
        if !words.iter().all(|w| is_word(w)) {
            return None;
        }
        let found = match words.as_slice() {
            [.., owner, name] => {
                self.any(|t| has_word(t, owner) && defines(t, name))
                    || self.any(|t| t.contains(&format!("{owner}::{name}")))
            }
            // A function or a test is defined; another word is used, at least.
            [name] if name.contains('_') => self.any(|t| defines(t, name)) || has_word(&self.manifest, name),
            [name] => self.any(|t| has_word(t, name)),
            [] => true,
        };
        (!found).then(|| format!("`{code}` isn't in the code"))
    }
}

/// A Rust text without its `//` comments (a line's end: a string holding `//` loses its own,
/// which no name is in).
pub fn without_comments(text: &str) -> String {
    let code = |l: &str| l.split_once("//").map_or(l, |(code, _)| code).to_string();
    text.lines().map(code).collect::<Vec<_>>().join("\n")
}

/// Whether `text` holds `name` as a whole word.
fn has_word(text: &str, name: &str) -> bool {
    let part = |c: char| c.is_alphanumeric() || c == '_';
    text.match_indices(name).any(|(i, _)| {
        let before = text.get(..i).and_then(|t| t.chars().next_back());
        let after = text.get(i + name.len()..).and_then(|t| t.chars().next());
        !before.is_some_and(part) && !after.is_some_and(part)
    })
}

/// Whether `text` defines `name`: an item, or a variant or a field at the start of its line.
fn defines(text: &str, name: &str) -> bool {
    const ITEMS: [&str; 9] = ["fn", "struct", "enum", "trait", "type", "const", "static", "mod", "macro_rules!"];
    text.lines().filter(|l| l.contains(name)).any(|l| {
        let l = l.trim_start();
        let member = l.trim_start_matches("pub(super) ").trim_start_matches("pub(crate) ").trim_start_matches("pub ");
        ITEMS.iter().any(|item| has_word(l, &format!("{item} {name}")))
            || member.strip_prefix(name).is_some_and(|rest| rest.starts_with(['(', ',', ':']) || rest.starts_with(" {"))
    })
}

/// What a page holds that can be checked.
#[derive(Default)]
struct Page {
    /// Each quoted code: the file named, the lines.
    excerpts: Vec<(String, Vec<String>)>,
    /// The names in `code`, and the target of the link each is under.
    names: Vec<(String, Option<String>)>,
    /// The links' targets.
    links: Vec<String>,
    /// The page in the other language, by its name.
    other: Option<String>,
}

impl Page {
    fn read(text: &str) -> Page {
        let mut page = Page::default();
        // Inside a fence: its language and the file it names.
        let mut fence: Option<(String, Vec<String>)> = None;
        for line in text.lines() {
            if let Some(info) = line.strip_prefix("```") {
                match fence.take() {
                    None => fence = Some((info.trim().to_string(), Vec::new())),
                    Some((info, lines)) => {
                        if let Some(file) = ["rust ", "css "].iter().find_map(|lang| info.strip_prefix(lang)) {
                            page.excerpts.push((file.trim().to_string(), lines));
                        }
                    }
                }
            } else if let Some((_, lines)) = &mut fence {
                lines.push(line.to_string());
            } else if let Some(other) = ["français: ", "english: "].iter().find_map(|k| line.strip_prefix(k)) {
                page.other = Some(other.trim_matches(['"', '[', ']']).to_string());
            } else {
                page.line(line);
            }
        }
        page
    }

    /// The names and the links of a line of text.
    fn line(&mut self, line: &str) {
        for (i, code) in line.split('`').enumerate().filter(|(i, _)| i % 2 == 1) {
            let before: usize = line.split('`').take(i).map(|p| p.len() + 1).sum();
            let after = line.get(before + code.len() + 1..).unwrap_or("");
            let target = after.strip_prefix("](").and_then(|t| Some(t.split_once(')')?.0.to_string()));
            self.names.push((code.to_string(), target));
        }
        let mut rest = line;
        while let Some((_, after)) = rest.split_once("](") {
            let Some((target, next)) = after.split_once(')') else { break };
            self.links.push(target.to_string());
            rest = next;
        }
    }

    /// All the code it cites, to compare with the page in the other language.
    fn cited(&self) -> BTreeSet<String> {
        let excerpts =
            self.excerpts.iter().map(|(file, lines)| format!("the excerpt of {file}:\n{}", lines.join("\n")));
        excerpts.chain(self.names.iter().map(|(name, _)| format!("`{name}`"))).collect()
    }
}

/// Whether the `quoted` lines are in `file`, in order: the first that isn't.
fn missing<'a>(quoted: &'a [String], file: &str) -> Option<&'a str> {
    let mut from = file.lines().map(str::trim);
    // After a `…`, the next line is anywhere below; else it follows the one before.
    let mut skips = true;
    for line in quoted.iter().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        if line == "…" {
            skips = true;
            continue;
        }
        let found = if std::mem::take(&mut skips) {
            from.any(|l| l == line)
        } else {
            from.by_ref().find(|l| !l.is_empty()) == Some(line)
        };
        if !found {
            return Some(line);
        }
    }
    None
}

/// `%20` and the like, read.
pub fn percent_decoded(target: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = target.bytes();
    while let Some(b) = bytes.next() {
        let hex = (b == b'%').then(|| bytes.clone().take(2).map(char::from).collect::<String>());
        match hex.and_then(|h| u8::from_str_radix(&h, 16).ok()) {
            Some(read) => {
                out.push(read);
                bytes.nth(1);
            }
            None => out.push(b),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// What is wrong in the page at `rel` (from the root).
fn problems_of(root: &Path, rel: &str, page: &Page, sources: &Sources) -> Vec<String> {
    let mut out = Vec::new();
    for (file, lines) in &page.excerpts {
        match std::fs::read_to_string(root.join(file)) {
            Err(_) => out.push(format!("an excerpt of `{file}`, which doesn't exist")),
            Ok(text) => {
                out.extend(missing(lines, &text).map(|l| format!("not in `{file}` (any more, or there): `{l}`")))
            }
        }
    }
    for (name, target) in &page.names {
        out.extend(sources.wrong(root, name));
        let Some(file) = target.as_deref().and_then(|t| t.strip_prefix(BLOB)) else { continue };
        let last = name.trim_end_matches("()").rsplit("::").next().unwrap_or(name);
        if let Some((_, text)) = sources.files.iter().find(|(path, _)| path == file)
            && !defines(text, last)
        {
            out.push(format!("`{name}` links to `{file}`, which doesn't define it"));
        }
    }
    for link in &page.links {
        if let Some(file) = link.strip_prefix(BLOB) {
            if !root.join(file).exists() {
                out.push(format!("a link to `{file}`, which doesn't exist"));
            }
        } else if !link.contains("://") {
            let at = root.join(rel).parent().map(|dir| dir.join(percent_decoded(link)));
            let inside = at.and_then(|p| p.canonicalize().ok()).zip(root.join(VAULT).canonicalize().ok());
            if !inside.is_some_and(|(p, vault)| p.starts_with(vault)) {
                out.push(format!("a link to `{link}`, which isn't in the vault (link to the code on GitHub)"));
            }
        }
    }
    out.into_iter().map(|p| format!("{rel}: {p}")).collect()
}

/// Read the vault's pages (`files`, from the root) and say what is wrong.
pub fn problems(root: &Path, files: &[String]) -> Vec<String> {
    let sources = Sources::read(root);
    let pages: Vec<(&String, Page)> = files
        .iter()
        .filter_map(|rel| Some((rel, Page::read(&std::fs::read_to_string(root.join(rel)).ok()?))))
        .collect();
    let mut out: Vec<String> = pages.iter().flat_map(|(rel, page)| problems_of(root, rel, page, &sources)).collect();
    for (rel, page) in &pages {
        let Some(other) = &page.other else {
            out.push(format!("{rel}: no `français:` or `english:` property names the page in the other language"));
            continue;
        };
        let named = format!("/{other}.md");
        let Some((_, twin)) = pages.iter().find(|(r, _)| r.ends_with(&named)) else {
            out.push(format!("{rel}: no page `{other}`"));
            continue;
        };
        out.extend(page.cited().difference(&twin.cited()).map(|c| format!("{rel}: only here, not in `{other}`: {c}")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sources(text: &str) -> Sources {
        Sources {
            files: vec![("crates/a/src/b.rs".into(), without_comments(text))],
            manifest: "indexing_slicing = 1".into(),
        }
    }

    #[test]
    fn a_name_that_is_gone_is_found() {
        let s = sources(
            "impl App {\n    fn act(&self) {}\n}\nenum Action {\n    Follow(u8),\n}\n// fn old_name() {}\nx(\"file.open\");",
        );
        let wrong = |code| s.wrong(Path::new("."), code);
        for fine in
            ["App::act", "Action::Follow", "act()", "file.open", "b.rs", "indexing_slicing", "two words", "&App"]
        {
            assert_eq!(wrong(fine), None, "{fine}");
        }
        for gone in ["App::acts", "Action::Gone", "old_name", "file.shut", "c.rs", "crates/none.rs", "Missing"] {
            assert!(wrong(gone).is_some(), "{gone}");
        }
    }

    #[test]
    fn an_excerpt_is_in_its_file_in_order() {
        let file = "fn a() {\n    one();\n\n    two();\n    three();\n}\n";
        let quoted = |t: &str| t.lines().map(String::from).collect::<Vec<_>>();
        assert_eq!(missing(&quoted("one();\ntwo();"), file), None);
        assert_eq!(missing(&quoted("one();\n…\nthree();"), file), None);
        assert_eq!(missing(&quoted("one();\nthree();"), file), Some("three();"), "something is left out: `…` says it");
        assert_eq!(missing(&quoted("two();\n…\none();"), file), Some("one();"));
    }

    #[test]
    fn a_page_is_read() {
        let page = Page::read(
            "---\nfrançais: \"[[Un clic]]\"\n---\nSee [`App::act`](https://x/a.rs) and `b`.\n```rust crates/a.rs\nx\n```\n```css b.css\nz\n```\n```text\ny\n```\n",
        );
        assert_eq!(page.other.as_deref(), Some("Un clic"));
        assert_eq!(page.names, [("App::act".into(), Some("https://x/a.rs".into())), ("b".into(), None)]);
        assert_eq!(
            page.excerpts,
            [("crates/a.rs".to_string(), vec!["x".to_string()]), ("b.css".to_string(), vec!["z".to_string()])]
        );
        assert_eq!(page.links, ["https://x/a.rs"]);
        assert_eq!(percent_decoded("A%20click.md"), "A click.md");
    }
}
