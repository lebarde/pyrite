# Pyrite roadmap: milestones and what's next

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-20 · **Change:** minor (G5.1: alpha gate re-measured) · **Target:** Obsidian 1.8.10

Forward-looking plan. The summary is [`ROADMAP.md`](../ROADMAP.md); the ranked work list is
[`gaps.md`](gaps.md); the numbers are in [`target-app-parity.md`](target-app-parity.md).

## Current focus

1. Alpha gate: every row passes; check it by hand on the desktop app, then call it alpha (the owner's decision).
2. Then: CSS theming polish, images and embeds in the editor, renaming updates links, tabs and splits; extensions (X0 prototype first) when scheduled.

## Alpha gate (core workflows)

What a typical Obsidian 1.8.10 user does every day, checked end to end on the main platform,
including save and reopen. Alpha when every row passes (partial = rough but completes).

| Core workflow | Works end to end? | Evidence | Hours to pass |
|---|---|---|---|
| Open/create a local vault directory | yes | folder picker (`vault.browse`), `pyrite --vault DIR`; `the_vault_picker_opens_a_folder` | — |
| Browse files and folders in file explorer | yes | `the_explorer_opens_notes_and_the_backlinks_follow` | — |
| Create, rename, move and delete notes | yes (move: by command) | explorer menu, New Note creates `Untitled.md`, delete to `.trash/`; `notes_are_created_and_deleted_from_the_explorer` | — |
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
| M7 | Search engine, export (PDF), 1.0 release | not started | ~40 h |
| X | Extensions (WASM) and the Obsidian plugin bridge: X0 prototype, X1–X2 core, X3–X4 bridge levels 1–2, X5 compatibility campaign ([extensions.md](extensions.md)) | designed | ~465 h |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-20 | minor | Extensions milestone X added ([extensions.md](extensions.md)) |
| 2026-10-20 | minor | G5.2: vault picker and note management pass the alpha gate rows |
| 2026-10-20 | minor | G5.1: alpha gate re-measured (explorer, wikilinks, switcher, palette, backlinks, editing pass) |
| 2026-10-17 | major | First version |
