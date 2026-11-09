# Pyrite roadmap: milestones and what's next

> **Last reviewed:** 2026-10-21 · **Last updated:** 2026-11-09 · **Change:** minor (the owner's decision: a new version) · **Target:** Obsidian 1.8.10

Forward-looking plan. The summary is [`ROADMAP.md`](../ROADMAP.md); the ranked work list is
[`gaps.md`](gaps.md); the numbers are in [`target-app-parity.md`](target-app-parity.md).

## Current focus

The catalog of 79 features was covered on 2026-10-21. The review that followed found two bugs that blocked beta and a few structural debts, and the focus moved from breadth to safety, depth and the code's shape.

On 2026-11-09 the catalog widened to 209 features and the owner decided on a new version, whose name and number are still to be chosen: the objectives change, and the parity percentage restarts from 52.2 % ([`ROADMAP.md`](../ROADMAP.md#a-new-version-the-owners-decision-2026-11-09)). The work then goes back to breadth, with milestone P.

1. **Alpha: reached on 2026-11-04** (the owner's call): every row of the gate below passes in automated tests and in the owner's hand use of the desktop app since 2026-10-21; what breaks is filed in [bugs/](../bugs/).
2. **S: data safety and speed** — done on 2026-10-21 (S1 linear index, S2 outside changes, S3
   file recovery).
3. **R: refactoring** ([refactoring.md](refactoring.md)): R3 typed parameters (before
   extensions), R4 with the tickets; R1 (tabs as values, the pane tree) and R2 done.
4. **Towards beta:** Markdown rendering (#18: math, Mermaid; callouts, code highlighting and
   footnotes done), then search, settings, properties, panes, navigation and editor depth (#6–#9, #19,
   #20), and a wider catalog (#22).
5. **P: the widened catalog** (2026-11-09): the [inventory](obsidian-inventory.md) names what Obsidian has and Pyrite doesn't; the coverage is now 52.2 % of 209 features. Everyday writing and navigation first (#26, #27, #28), then the core plugins, search, canvas and media (#25, #29, #30, #31). Bases (#24) are reserved for later.
6. **X: extensions** (prototype X0 first) when scheduled, after R2 and R3
   ([extensions.md](extensions.md)).

## Alpha gate (core workflows)

What a typical Obsidian 1.8.10 user does every day, checked end to end on the main platform,
including save and reopen. Alpha when every row passes (partial = rough but completes). Passed: alpha on 2026-11-04.

| Core workflow | Works end to end? | Evidence | Hours to pass |
|---|---|---|---|
| Open/create a local vault directory | yes | folder picker (`vault.browse`), `pyrite --vault DIR`; `the_vault_picker_opens_a_folder` | — |
| Browse files and folders in file explorer | yes | `the_explorer_opens_notes_and_the_backlinks_follow` | — |
| Create, rename, move and delete notes | yes (move: by command) | explorer menu, New Note creates `Untitled.md`, delete to `.trash/`; `notes_are_created_and_deleted_from_the_explorer` | — |
| Edit note with undo/redo and atomic save | yes | rendered editor, autosave (`notes_are_saved_after_a_pause_in_typing`), byte-exact save | — |
| Insert, resolve and follow `[[wikilinks]]` | yes (typed with suggestions after `[[`, or by command) | `follow_link_uses_the_link_at_the_position_and_resolves_in_the_vault`, `clicking_a_rendered_link_follows_it` | — |
| Quick Switcher (`Ctrl+O`) to jump between notes | yes | `the_quick_switcher_opens_a_note` | — |
| Command Palette (`Ctrl+P`) to run commands | yes (`Mod+P`, and `Mod+Shift+P`) | `the_palette_moves_with_arrows_and_runs_with_enter` | — |
| Backlinks panel showing incoming links | yes | vault index, `the_explorer_opens_notes_and_the_backlinks_follow` | — |

## Milestones

| # | Milestone | State | Remaining |
|---|---|---|---|
| M0 | Skeleton, CI, catalog, and baseline tests | complete | 0 h |
| M1 | Vault model, local note store, wikilinks, atomic I/O | complete (M1.1–M1.6, lossless Markdown G4.1, vault index G5.1) | 0 h |
| M2 | Markdown editing, formatting and preview | in progress: formatting commands (M2.1–M2.5), rendered editor with Live Preview / Source / Reading (G4.2–G4.5), images and embeds (G6) done; callouts, code highlighting, footnotes (2026-10-22); left: math, Mermaid (gap #18), editor depth (#20) | ~42 h |
| M3 | UI shell, file explorer, command palette and quick switcher | nearly complete (M3.1–M3.2, G5.1–G5.2, fuzzy ranking G6); left: drag and drop in the explorer | ~15 h |
| M4 | Frontmatter properties and tag management | done: commands (M4.1), frontmatter kept verbatim (G4.1), properties panel and tags pane (G6); typed properties and properties in the note (#8, 2026-11-05) | done |
| M5 | Multi-pane workspace (splits, tabs) and backlinks view | done: backlinks panel, sidebar toggles, tabs, tabs restored with the vault, panes as a tree with a tab bar each (G9, R1) (#9, 2026-11-05) | done |
| M6 | Visualizations (local/global graph view, canvas) | in progress: graph view (global and local, filters, folder colours, animated layout, time-lapse, SVG export), Canvas (M8, JSON Canvas); left: force settings, query groups, sidebar local graph (#11), canvas depth (#12) | ~18 h |
| M7 | Search pane, export (PDF), settings UI, platforms (macOS, Windows, web), 1.0 release | in progress: search pane with a query language, PDF export, settings window (G6, G9); left: search depth (#6), settings (#7), PDF depth (#13), platforms and packaging (#10), release (owner's call) | ~40 h |
| S | Data safety and speed: the vault index in linear time, changes made outside Pyrite detected and never overwritten, file recovery ([gaps.md](gaps.md) #15, #16, #21) | complete (S1–S3, 2026-10-21) | 0 h |
| R | Refactoring: R1 tabs as values, R2 command traits as flags, R3 typed parameters, R4 long UI functions ([refactoring.md](refactoring.md)) | in progress: R1 and R2 done | ~10 h |
| T | CSS theming and visual polish: theme vocabulary review, built-in light/dark refinement, theme settings | in progress: coherent CSS subset, vocabulary as data, variable tiers, accent/size/font settings (T1–T4, [theming.md](theming.md)), fonts and appearance in the settings window; left: more bundled fonts, side-by-side comparison (#5) | ~8 h |
| P | The widened catalog: editing and settings (#26), links and navigation (#27), files (#28), core plugins (#25), search (#29), canvas (#30), media (#31) ([obsidian-inventory.md](obsidian-inventory.md)) | not started | ~195 h |
| B | Bases (#24): `.base` files, expression language, table, cards, list and kanban views; after the target, reserved for later | not started | ~120 h |
| X | Extensions (WASM) and the Obsidian plugin bridge: X0 prototype, X1–X2 core, X3–X4 bridge levels 1–2, X5 compatibility campaign ([extensions.md](extensions.md)) | designed; after R2 and R3 | ~465 h |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-09 | minor | The owner's decision: a new version, the parity percentage restarts from the widened catalog |
| 2026-11-09 | minor | Milestones P (the widened catalog) and B (Bases, for later) |
| 2026-11-04 | minor | Alpha reached (the owner's call) |
| 2026-10-22 | minor | M2: code highlighting and footnotes |
| 2026-10-21 | minor | R1 done (pane tree); M5 narrowed |
| 2026-10-21 | minor | Milestone S complete; R2 done; bugs filed in bugs/ |
| 2026-10-21 | minor | Review after catalog 100%: focus rewritten, milestones M2–M7 brought up to date, milestones S (data safety and speed) and R (refactoring) added |
| 2026-10-21 | minor | Renaming updates links; Files and links settings |
| 2026-10-20 | minor | Settings window and formatting bar |
| 2026-10-20 | minor | Tabs landed (M5: splits left) |
| 2026-10-20 | minor | T1–T4: theming milestone mostly done |
| 2026-10-20 | minor | Milestones M1–M7 brought up to date, milestone T (theming) added, focus rewritten |
| 2026-10-20 | minor | Extensions milestone X added ([extensions.md](extensions.md)) |
| 2026-10-20 | minor | G5.2: vault picker and note management pass the alpha gate rows |
| 2026-10-20 | minor | G5.1: alpha gate re-measured (explorer, wikilinks, switcher, palette, backlinks, editing pass) |
| 2026-10-17 | major | First version |
