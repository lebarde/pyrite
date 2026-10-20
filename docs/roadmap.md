# Pyrite roadmap: milestones and what's next

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-20 · **Change:** minor (G5.1: alpha gate re-measured) · **Target:** Obsidian 1.8.10

Forward-looking plan. The summary is [`ROADMAP.md`](../ROADMAP.md); the ranked work list is
[`gaps.md`](gaps.md); the numbers are in [`target-app-parity.md`](target-app-parity.md).

## Current focus

1. Alpha gate: a folder picker for opening a vault; create, rename, move and delete notes from the file explorer.
2. Then: images and embeds in the editor, tabs and splits, extension API (dynamic commands).

## Alpha gate (core workflows)

What a typical Obsidian 1.8.10 user does every day, checked end to end on the main platform,
including save and reopen. Alpha when every row passes (partial = rough but completes).

| Core workflow | Works end to end? | Evidence | Hours to pass |
|---|---|---|---|
| Open/create a local vault directory | partial | `pyrite --vault DIR`, `vault.open` (palette asks for the folder); no folder picker yet | ~4 |
| Browse files and folders in file explorer | yes | `the_explorer_opens_notes_and_the_backlinks_follow` | — |
| Create, rename, move and delete notes | partial | `file.new`, `file.save` | ~10 |
| Edit note with undo/redo and atomic save | yes | rendered editor, autosave (`notes_are_saved_after_a_pause_in_typing`), byte-exact save | — |
| Insert, resolve and follow `[[wikilinks]]` | yes | `follow_link_uses_the_link_at_the_position_and_resolves_in_the_vault`, `clicking_a_rendered_link_follows_it` | — |
| Quick Switcher (`Ctrl+O`) to jump between notes | yes | `the_quick_switcher_opens_a_note` | — |
| Command Palette (`Ctrl+P`) to run commands | yes (`Mod+Shift+P`) | `the_palette_moves_with_arrows_and_runs_with_enter` | — |
| Backlinks panel showing incoming links | yes | vault index, `the_explorer_opens_notes_and_the_backlinks_follow` | — |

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
| 2026-10-20 | minor | G5.1: alpha gate re-measured (explorer, wikilinks, switcher, palette, backlinks, editing pass) |
| 2026-10-17 | major | First version |
