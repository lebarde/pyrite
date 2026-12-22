//! `cargo xtask stats`: lines of Rust, `#[test]` functions and registered commands per crate.
//! These are the "measured" numbers of ROADMAP.md (never estimate what you can count).
//!
//! `--comments` adds how much of the code is explained: per crate, then the files with the
//! fewest comments. `--functions` lists the longest functions. Both count lines the same
//! simple way (a line is code, a comment — `//`, `///`, `//!` — or blank) and leave tests out:
//! test files (`tests.rs`, `tests/`, `bench.rs`) and everything from a file's `#[cfg(test)]`
//! on, where Pyrite keeps its test modules.

use std::path::{Path, PathBuf};

#[derive(Default, Clone)]
struct Count {
    lines: usize,
    tests: usize,
    commands: usize,
    /// Production code only (tests left out, as above).
    code: usize,
    comments: usize,
}

/// One production file's lines.
struct FileCount {
    path: String,
    code: usize,
    comments: usize,
}

/// A function and its length in lines (signature to closing brace).
struct Function {
    at: String,
    name: String,
    lines: usize,
}

fn is_test_file(p: &Path) -> bool {
    p.components().any(|c| c.as_os_str() == "tests" || c.as_os_str() == "tests_behavior")
        || p.file_name().is_some_and(|n| n == "tests.rs" || n == "bench.rs")
}

/// The part of a file that ships: up to its inline `#[cfg(test)] mod … {` (a `mod tests;`
/// declaration only names another file).
fn production(text: &str) -> &str {
    let mut from = 0;
    while let Some(i) = text.get(from..).and_then(|t| t.find("\n#[cfg(test)]\nmod ")) {
        let at = from + i;
        let line = text.get(at + 14..).and_then(|t| t.lines().next()).unwrap_or("");
        if line.trim_end().ends_with('{') {
            return text.get(..at).unwrap_or(text);
        }
        from = at + 1;
    }
    text
}

fn files(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 32 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "target") {
                continue;
            }
            files(&p, out, depth + 1);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Code and comment lines of a production text.
fn lines_of(text: &str) -> (usize, usize) {
    let (mut code, mut comments) = (0, 0);
    for l in text.lines().map(str::trim) {
        if l.starts_with("//") {
            comments += 1;
        } else if !l.is_empty() {
            code += 1;
        }
    }
    (code, comments)
}

/// The braces of a line that are code: not in a `// comment`, a `"string"` (a string may span
/// lines: `in_str` carries it over) or a `'{'` char. A raw string on one line has no escapes;
/// one over several is read as a plain one.
fn braces(line: &str, in_str: &mut bool) -> i64 {
    let mut depth = 0;
    let mut chars = line.chars().peekable();
    let mut before = ' ';
    while let Some(c) = chars.next() {
        let raw = std::mem::replace(&mut before, c) == 'r';
        if *in_str {
            match c {
                '\\' => {
                    chars.next();
                }
                '"' => *in_str = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' if raw && chars.clone().any(|c| c == '"') => {
                chars.find(|c| *c == '"');
            }
            '"' => *in_str = true,
            '/' if chars.peek() == Some(&'/') => break,
            // A char literal (`'{'`, `'\''`), not a lifetime (`'a`).
            '\'' => {
                let rest: String = chars.clone().take(4).collect();
                let skip = if rest.starts_with('\\') {
                    rest.get(2..).and_then(|r| r.find('\'')).map(|k| k + 3)
                } else {
                    rest.get(1..).filter(|r| r.starts_with('\'')).map(|_| 2)
                };
                for _ in 0..skip.unwrap_or(0) {
                    chars.next();
                }
            }
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
    }
    depth
}

/// Functions by brace counting from each `fn` line.
fn functions(text: &str, at: &str, out: &mut Vec<Function>) {
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let l = lines.get(i).map_or("", |l| l.trim_start());
        let head = l
            .trim_start_matches("pub(crate) ")
            .trim_start_matches("pub(super) ")
            .trim_start_matches("pub ")
            .trim_start_matches("const ")
            .trim_start_matches("async ");
        let Some(rest) = head.strip_prefix("fn ") else {
            i += 1;
            continue;
        };
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let (mut depth, mut opened, mut in_str) = (0i64, false, false);
        let mut j = i;
        while j < lines.len() {
            let line = lines.get(j).copied().unwrap_or("");
            let before = depth;
            depth += braces(line, &mut in_str);
            opened |= depth > before || (depth == before && line.contains('{') && line.contains('}'));
            // A declaration without a body (`fn f();` in a trait).
            if !opened && line.trim_end().ends_with(';') {
                break;
            }
            if opened && depth <= 0 {
                break;
            }
            j += 1;
        }
        if opened {
            out.push(Function { at: format!("{at}:{}", i + 1), name, lines: j + 1 - i });
        }
        // Nested functions are measured inside their parent only.
        i = j + 1;
    }
}

pub fn run(root: &Path, rest: &[&str]) -> Result<(), String> {
    let show_comments = rest.contains(&"--comments");
    let show_functions = rest.contains(&"--functions");
    let mut rows = Vec::new();
    let mut prod_files = Vec::new();
    let mut fns = Vec::new();
    let mut groups: Vec<(String, PathBuf)> = Vec::new();
    for group in ["crates", "apps"] {
        let Ok(entries) = std::fs::read_dir(root.join(group)) else { continue };
        let mut dirs: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            let name = d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            groups.push((format!("{group}/{name}"), d));
        }
    }
    groups.push(("xtask".into(), root.join("xtask")));
    for (name, dir) in &groups {
        let mut c = Count::default();
        let mut list = Vec::new();
        files(dir, &mut list, 0);
        for p in list {
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            c.lines += text.lines().count();
            c.tests += text.matches("#[test]").count();
            c.commands += text.matches("CommandSpec::new(").count();
            if is_test_file(&p) {
                continue;
            }
            let shipped = production(&text);
            let (code, comments) = lines_of(shipped);
            c.code += code;
            c.comments += comments;
            let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().to_string();
            functions(shipped, &rel, &mut fns);
            prod_files.push(FileCount { path: rel, code, comments });
        }
        rows.push((name.clone(), c));
    }
    let pct = |c: usize, k: usize| if c + k == 0 { 0.0 } else { 100.0 * k as f64 / (c + k) as f64 };
    println!(
        "{:<28} {:>8} {:>7} {:>9} {:>8} {:>9} {:>6}",
        "crate", "lines", "tests", "commands", "code", "comments", "%"
    );
    let mut total = Count::default();
    for (name, c) in &rows {
        println!(
            "{:<28} {:>8} {:>7} {:>9} {:>8} {:>9} {:>6.1}",
            name,
            c.lines,
            c.tests,
            c.commands,
            c.code,
            c.comments,
            pct(c.code, c.comments)
        );
        total.lines += c.lines;
        total.tests += c.tests;
        total.commands += c.commands;
        total.code += c.code;
        total.comments += c.comments;
    }
    println!(
        "{:<28} {:>8} {:>7} {:>9} {:>8} {:>9} {:>6.1}",
        "total",
        total.lines,
        total.tests,
        total.commands,
        total.code,
        total.comments,
        pct(total.code, total.comments)
    );
    println!("(code, comments and % leave the tests out: `lines` counts everything)");
    if show_comments {
        prod_files.retain(|f| f.code >= 150);
        prod_files.sort_by(|a, b| pct(a.code, a.comments).total_cmp(&pct(b.code, b.comments)));
        println!("\nFiles of 150+ code lines, fewest comments first:");
        println!("{:>6} {:>6}  file", "code", "%");
        for f in prod_files.iter().take(30) {
            println!("{:>6} {:>6.1}  {}", f.code, pct(f.code, f.comments), f.path);
        }
    }
    if show_functions {
        fns.retain(|f| f.lines >= 100);
        fns.sort_by_key(|f| std::cmp::Reverse(f.lines));
        println!("\nFunctions of 100+ lines (tests left out):");
        for f in &fns {
            println!("{:>6}  {}  {}", f.lines, f.name, f.at);
        }
    }
    Ok(())
}
