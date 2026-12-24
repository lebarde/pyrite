//! `cargo xtask docs`: the progress-docs standard, checked.
//!
//! - every progress doc (ROADMAP.md and docs/*.md, except generated ones) starts with a status
//!   line `> **Last reviewed:** … · **Last updated:** … · **Change:** …`;
//! - every relative Markdown link in the root's documents and docs/ points to a file that exists;
//! - the visits of the code (docs/code) name and quote code that exists ([`crate::visits`]);
//! - so do the names that the code's own comments cite ([`crate::comments`]).

use std::path::{Path, PathBuf};

/// Generated files: no status line required (their generator owns them).
const GENERATED: &[&str] = &["docs/parity-checklist.md"];

pub fn status_problems(rel: &str, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    if GENERATED.contains(&rel) {
        return out;
    }
    let head: Vec<&str> = text.lines().take(12).collect();
    let status = head.iter().find(|l| l.starts_with("> **Last reviewed:**"));
    match status {
        None => out.push(format!("{rel}: no `> **Last reviewed:** …` status line in the first 12 lines")),
        Some(l) => {
            for part in ["**Last updated:**", "**Change:**"] {
                if !l.contains(part) {
                    out.push(format!("{rel}: the status line lacks {part}"));
                }
            }
        }
    }
    out
}

/// Relative link targets of `](target)` in a Markdown text (no URLs, no pure anchors).
pub fn relative_links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_code = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        let mut rest = line;
        while let Some(i) = rest.find("](") {
            let after = rest.get(i + 2..).unwrap_or("");
            let Some(end) = after.find(')') else { break };
            let target = after.get(..end).unwrap_or("").split_whitespace().next().unwrap_or("");
            let target = target.split('#').next().unwrap_or("");
            let external = target.contains("://") || target.starts_with("mailto:");
            if !target.is_empty() && !external {
                out.push(target.to_string());
            }
            rest = after.get(end..).unwrap_or("");
        }
    }
    out
}

fn md_files(root: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = ["README.md", "AGENTS.md", "ROADMAP.md", "CHANGELOG.md", "ATTRIBUTION.md"]
        .iter()
        .map(|f| root.join(f))
        .filter(|p| p.exists())
        .collect();
    markdown_in(&root.join("docs"), &mut files);
    files
}

/// The Markdown files of a folder and its subfolders, in order (a vault's hidden ones aside).
fn markdown_in(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            if !path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
                markdown_in(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "md") {
            out.push(path);
        }
    }
}

pub fn run(root: &Path) -> Result<(), String> {
    let mut problems = Vec::new();
    let files = md_files(root);
    for path in &files {
        let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(path).map_err(|e| format!("{rel}: {e}"))?;
        // (A folder of docs/ is a book of its own, whose first page says where it stands.)
        if rel == "ROADMAP.md" || rel.strip_prefix("docs/").is_some_and(|name| !name.contains('/')) {
            problems.extend(status_problems(&rel, &text));
        }
        let base = path.parent().unwrap_or(root);
        for link in relative_links(&text) {
            if !base.join(crate::visits::percent_decoded(&link)).exists() {
                problems.push(format!("{rel}: broken link `{link}`"));
            }
        }
    }
    let visits: Vec<String> = files
        .iter()
        .filter_map(|p| p.strip_prefix(root).ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .filter(|rel| rel.starts_with(crate::visits::VAULT))
        .collect();
    problems.extend(crate::visits::problems(root, &visits));
    problems.extend(crate::comments::problems(root));
    if problems.is_empty() {
        println!("docs: {} file(s) checked, status lines, links and names cited OK", files.len());
        Ok(())
    } else {
        Err(format!("{} docs problem(s):\n  {}", problems.len(), problems.join("\n  ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_line_is_required() {
        let ok = "# T\n\n> **Last reviewed:** 2026-01-01 · **Last updated:** 2026-01-02 · **Change:** minor (x)\n";
        assert!(status_problems("docs/x.md", ok).is_empty());
        assert_eq!(status_problems("docs/x.md", "# T\n").len(), 1);
        assert!(status_problems("docs/parity-checklist.md", "# generated").is_empty());
    }

    #[test]
    fn finds_relative_links_only() {
        let t = "[a](gaps.md) [b](https://x.y) [c](#top) [d](../ROADMAP.md#numbers)\n```\n[e](nope.md)\n```\n";
        assert_eq!(relative_links(t), vec!["gaps.md".to_string(), "../ROADMAP.md".into()]);
    }
}
