//! `cargo xtask docs`: the progress-docs standard, checked.
//!
//! - every progress doc (ROADMAP.md and docs/*.md, except generated ones) starts with a status
//!   line `> **Last reviewed:** … · **Last updated:** … · **Change:** …` and ends with a
//!   `## Revision history` table;
//! - every relative Markdown link in README.md, AGENTS.md, ROADMAP.md, ATTRIBUTION.md and docs/
//!   points to a file that exists.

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
    if !text.lines().any(|l| l.trim() == "## Revision history") {
        out.push(format!("{rel}: no `## Revision history` section"));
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
    let mut files: Vec<PathBuf> = ["README.md", "AGENTS.md", "ROADMAP.md", "ATTRIBUTION.md"]
        .iter()
        .map(|f| root.join(f))
        .filter(|p| p.exists())
        .collect();
    if let Ok(dir) = std::fs::read_dir(root.join("docs")) {
        let mut docs: Vec<PathBuf> =
            dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "md")).collect();
        docs.sort();
        files.extend(docs);
    }
    files
}

pub fn run(root: &Path) -> Result<(), String> {
    let mut problems = Vec::new();
    let files = md_files(root);
    for path in &files {
        let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let text = std::fs::read_to_string(path).map_err(|e| format!("{rel}: {e}"))?;
        if rel == "ROADMAP.md" || rel.starts_with("docs/") {
            problems.extend(status_problems(&rel, &text));
        }
        let base = path.parent().unwrap_or(root);
        for link in relative_links(&text) {
            if !base.join(&link).exists() {
                problems.push(format!("{rel}: broken link `{link}`"));
            }
        }
    }
    if problems.is_empty() {
        println!("docs: {} file(s) checked, status lines, histories and links OK", files.len());
        Ok(())
    } else {
        Err(format!("{} docs problem(s):\n  {}", problems.len(), problems.join("\n  ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_line_and_history_are_required() {
        let ok = "# T\n\n> **Last reviewed:** 2026-01-01 · **Last updated:** 2026-01-02 · **Change:** minor (x)\n\n## Revision history\n";
        assert!(status_problems("docs/x.md", ok).is_empty());
        assert_eq!(status_problems("docs/x.md", "# T\n").len(), 2);
        assert!(status_problems("docs/parity-checklist.md", "# generated").is_empty());
    }

    #[test]
    fn finds_relative_links_only() {
        let t = "[a](gaps.md) [b](https://x.y) [c](#top) [d](../ROADMAP.md#numbers)\n```\n[e](nope.md)\n```\n";
        assert_eq!(relative_links(t), vec!["gaps.md".to_string(), "../ROADMAP.md".into()]);
    }
}
