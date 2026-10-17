# Pyrite roadmap: milestones and what's next

> **Last reviewed:** 2026-10-17 · **Last updated:** 2026-10-17 · **Change:** major (first version) · **Target:** Obsidian 1.8.10

Forward-looking plan. The summary is [`ROADMAP.md`](../ROADMAP.md); the ranked work list is
[`gaps.md`](gaps.md); the numbers are in [`target-app-parity.md`](target-app-parity.md).

## Current focus

1. Phase 1 closure: skeleton validation, complete Obsidian catalog, initial progression docs.
2. Phase 2 (Noyau / Core): Vault model, local Markdown file store, Wikilink index, atomic note save & reopen.

## Alpha gate (core workflows)

What a typical Obsidian 1.8.10 user does every day, checked end to end on the main platform,
including save and reopen. Alpha when every row passes (partial = rough but completes).

| Core workflow | Works end to end? | Evidence | Hours to pass |
|---|---|---|---|
| Open/create a local vault directory | no | CLI only | ~10 |
| Browse files and folders in file explorer | no | not started | ~15 |
| Create, rename, move and delete notes | partial | `file.new`, `file.save` | ~10 |
| Edit note with undo/redo and atomic save | partial | `crates/engine/src/tests.rs` | ~10 |
| Insert, resolve and follow `[[wikilinks]]` | no | not started | ~20 |
| Quick Switcher (`Ctrl+O`) to jump between notes | no | not started | ~15 |
| Command Palette (`Ctrl+P`) to run commands | partial | CLI/engine only | ~10 |
| Backlinks panel showing incoming links | no | not started | ~15 |

## Milestones

| # | Milestone | State | Remaining |
|---|---|---|---|
| M0 | Skeleton, CI, catalog, and baseline tests | complete | 0 h |
| M1 | Vault model, local note store, Wikilinks, atomic I/O | not started | ~25 h |
| M2 | Markdown editing, formatting & preview | not started | ~30 h |
| M3 | UI shell, file tree explorer, command palette & quick switcher | not started | ~25 h |
| M4 | Frontmatter properties & tag management | not started | ~20 h |
| M5 | Multi-pane workspace (splits, tabs) & backlinks view | not started | ~25 h |
| M6 | Visualizations (local/global Graph view, Canvas) | not started | ~50 h |
| M7 | Search engine, export (PDF), extensions (MCP/WASM), 1.0 release | not started | ~60 h |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-17 | major | First version |
