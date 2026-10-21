# Pyrite roadmap: milestones and what's next

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-21 · **Change:** minor (graph view) · **Target:** Obsidian 1.8.10

Forward-looking plan. The summary is [`ROADMAP.md`](../ROADMAP.md); the ranked work list is
[`gaps.md`](gaps.md); the numbers are in [`target-app-parity.md`](target-app-parity.md).

## Current focus

1. **Alpha:** every row of the gate below passes in automated tests; check it by hand on the
   desktop app (`cargo run -p pyrite -- --vault DIR`), then call it alpha (the owner's decision).
2. **T: CSS theming and visual polish:** the subset, the vocabulary and the settings are done
   (T1–T4), with a settings window; left: font settings in it, more bundled fonts, a
   side-by-side look.
3. **Towards beta:** images and embeds, search pane,
   more settings (gap #7), split panes ([gaps.md](gaps.md) has the ranked list). Tabs and the
   settings window are done.
4. **X: extensions** (prototype X0 first) when scheduled ([extensions.md](extensions.md)).

## Alpha gate (core workflows)

What a typical Obsidian 1.8.10 user does every day, checked end to end on the main platform,
including save and reopen. Alpha when every row passes (partial = rough but completes).

| Core workflow | Works end to end? | Evidence | Hours to pass |
|---|---|---|---|
| Open/create a local vault directory | yes | folder picker (`vault.browse`), `pyrite --vault DIR`; `the_vault_picker_opens_a_folder` | — |
| Browse files and folders in file explorer | yes | `the_explorer_opens_notes_and_the_backlinks_follow` | — |
| Create, rename, move and delete notes | yes (move: by command) | explorer menu, New Note creates `Untitled.md`, delete to `.trash/`; `notes_are_created_and_deleted_from_the_explorer` | — |
| Edit note with undo/redo and atomic save | yes | rendered editor, autosave (`notes_are_saved_after_a_pause_in_typing`), byte-exact save | — |
| Insert, resolve and follow `[[wikilinks]]` | yes (typed with suggestions after `[[`, or by command) | `follow_link_uses_the_link_at_the_position_and_resolves_in_the_vault`, `clicking_a_rendered_link_follows_it` | — |
| Quick Switcher (`Ctrl+O`) to jump between notes | yes | `the_quick_switcher_opens_a_note` | — |
| Command Palette (`Ctrl+P`) to run commands | yes (`Mod+Shift+P`) | `the_palette_moves_with_arrows_and_runs_with_enter` | — |
| Backlinks panel showing incoming links | yes | vault index, `the_explorer_opens_notes_and_the_backlinks_follow` | — |

## Milestones

| # | Milestone | State | Remaining |
|---|---|---|---|
| M0 | Skeleton, CI, catalog, and baseline tests | complete | 0 h |
| M1 | Vault model, local note store, wikilinks, atomic I/O | complete (M1.1–M1.6, lossless Markdown G4.1, vault index G5.1) | 0 h |
| M2 | Markdown editing, formatting and preview | in progress: formatting commands (M2.1–M2.5), rendered editor with Live Preview / Source / Reading (G4.2–G4.5) done; left: images and embeds, callouts, code highlighting, math rendering | ~30 h |
| M3 | UI shell, file explorer, command palette and quick switcher | nearly complete (M3.1–M3.2, G5.1–G5.2); left: fuzzy ranking, drag and drop in the explorer | ~8 h |
| M4 | Frontmatter properties and tag management | in progress: commands (M4.1), frontmatter kept verbatim (G4.1); left: properties view, tags pane | ~15 h |
| M5 | Multi-pane workspace (splits, tabs) and backlinks view | in progress: backlinks panel, sidebar toggles (G5.1–G5.2), tabs (commands, tab bar, open in new tab); left: splits, pinned tabs, tabs restored on restart | ~12 h |
| M6 | Visualizations (local/global graph view, canvas) | in progress: graph view (global and local, filters, folder colours, animated force layout, `graph.data`, `graph.exportSvg`); left: force settings, query groups, sidebar local graph, canvas | ~45 h |
| M7 | Search pane, export (PDF), settings UI, platforms (macOS, Windows, web), 1.0 release | not started (`search.global` exists as a command) | ~70 h |
| T | CSS theming and visual polish: theme vocabulary review, built-in light/dark refinement, theme settings | in progress: coherent CSS subset, vocabulary as data, variable tiers, accent/size/font settings (T1–T4, [theming.md](theming.md)); left: settings UI, fonts, side-by-side comparison | ~10 h |
| X | Extensions (WASM) and the Obsidian plugin bridge: X0 prototype, X1–X2 core, X3–X4 bridge levels 1–2, X5 compatibility campaign ([extensions.md](extensions.md)) | designed | ~465 h |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-21 | minor | Renaming updates links; Files and links settings |
| 2026-10-20 | minor | Settings window and formatting bar |
| 2026-10-20 | minor | Tabs landed (M5: splits left) |
| 2026-10-20 | minor | T1–T4: theming milestone mostly done |
| 2026-10-20 | minor | Milestones M1–M7 brought up to date, milestone T (theming) added, focus rewritten |
| 2026-10-20 | minor | Extensions milestone X added ([extensions.md](extensions.md)) |
| 2026-10-20 | minor | G5.2: vault picker and note management pass the alpha gate rows |
| 2026-10-20 | minor | G5.1: alpha gate re-measured (explorer, wikilinks, switcher, palette, backlinks, editing pass) |
| 2026-10-17 | major | First version |
