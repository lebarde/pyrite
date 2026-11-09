# Pyrite parity with Obsidian 1.8.10

> **Last reviewed:** 2026-10-21 · **Last updated:** 2026-10-23 · **Change:** minor (the behaviour tests' new place) · **Target:** Obsidian 1.8.10

The authoritative assessment of how close Pyrite is to Obsidian 1.8.10. [`ROADMAP.md`](../ROADMAP.md)
summarizes it; [`gaps.md`](gaps.md) itemizes every shortfall; the generated catalog coverage is
[`parity-checklist.md`](parity-checklist.md).

## Method

- **What we measure against:** Obsidian 1.8.10 (exact version, platform, how the version was read).
- **How:** black-box observation only (AGENTS.md § Clean room): its UI with synthetic documents,
  its public documentation, file *listings* of its installation. Observations live in
  `plan/observations/` (local, never committed).
- **Measured numbers** come from tools (`cargo xtask parity`, `cargo xtask stats`, benchmarks).
- **Estimated numbers** are depth × weight sums over the tables below; each row says its evidence.
  The 2026-10-20 depths are a judgement from the features and tests that landed, not yet a
  side-by-side comparison with the reference application (none has been made since the first
  version); treat them as ±10 points.
- **Hours** are agent wall-clock, calibrated on this repo's merged work (lines and hours per PR).

## Feature areas

Percent is depth and fidelity against Obsidian 1.8.10, not presence. Weight is the estimated share of
a typical user's time in the area (the column sums to 100).

| Area | Weight | Parity | Hours | Evidence and what's missing |
|---|---|---|---|---|
| Editing basics (typing, caret, selection, undo) | 25 | 50% | ~22 | rendered editor: caret and selection from the layout, mouse select/drag, visual Up/Down/Page, word and paragraph moves and deletes, clipboard, IME commit, undo per note, autosave, Focus Mode (`tests_behavior/`, `crates/ui` tests) · missing: slash commands, multiple cursors, moving lines, drag-and-drop of text, spell check ([gaps.md](gaps.md) #20) |
| Markdown formatting (headings, lists, code) | 20 | 56% | ~20 | lossless source, Live Preview / Source / Reading, inline syntax, lists and to-dos, quotes, code fences with syntax highlighting, GFM tables, folding, embedded pictures and notes, callouts (icons, click to fold), footnotes (numbered and gathered in Reading view), Mermaid diagrams (flowchart, sequence, pie), LaTeX math (inline and `$$` blocks, PDF too) · missing: other Mermaid diagram types, list indentation commands (#18) |
| Vault & File operations (notes, folders, atomic save) | 20 | 50% | ~25 | open (picker with recent vaults, last vault reopened at launch, `--vault`), create (`Untitled.md`, location setting), rename and move with links updated, delete to `.trash/`, attachments (drop to attach), atomic byte-exact save, autosave · changes made outside Pyrite detected and never overwritten, linear index (5,000 notes in 0.49 s), snapshots (File recovery) · missing: drag and drop in the explorer, Markdown links on rename |
| Wikilinks & Link graph (resolution, backlinks) | 15 | 60% | ~15 | vault index kept current, Obsidian resolution (path, then shortest name match), follow by click or `Mod+Enter`, backlinks panel, `[[` suggestions with headings and aliases, links follow renames, unlinked mentions, outgoing-links panel, page preview · missing: block links |
| Navigation & Search (Quick Switcher, search, palette) | 10 | 55% | ~15 | fuzzy command palette and Quick Switcher, find/replace in the note, search pane with a query language, tags pane, outline, regex and `line:`/`section:`, replace across files, bookmarks and their groups, random note |
| Visualizations & Properties (Graph, Canvas, YAML) | 10 | 45% | ~30 | typed properties (panel and note), tags pane, global and local graph (filters, animation, SVG export, time-lapse), Canvas (JSON Canvas) · missing: force settings and groups (#11), canvas depth (#12) |

Weighted feature depth: **Σ weight × parity / 100 ≈ 51%** (was ≈ 42% before the search pane, panels, embeds, graph and canvas; ≈ 39% on 2026-10-20, ≈ 9.5% on 2026-10-17). The catalog (52.2 % of 209 features since 2026-11-09) measures coverage of listed features, not this depth ([gaps.md](gaps.md) #22).

## Readiness numbers

| Audience | Ready | Hours to ~95% | Work that dominates |
|---|---|---|---|
| Full target | ~30% | ~450 h (plus ~465 h for extensions and the plugin bridge, [extensions.md](extensions.md)) | canvas, graph, settings, panes, plugins, themes |
| Mainstream user | ~50% | ~130 h | outside changes and large vaults, Markdown rendering (callouts, math, code), navigation, settings |
| Essentials user | ~70% | ~11 h | the hand check of the alpha gate |

Discounts applied to the mainstream and essentials numbers (each with its evidence): no person
has used the desktop app on a real vault yet (the owner starts on 2026-10-21); large vaults and outside changes were fixed on 2026-10-21 (all evidence is automated tests and headless
screenshots); only Linux has been built and run; exchanging files with Obsidian 1.8.10 users is
safe for Markdown (byte-exact saves) but the `.obsidian/` settings are not read.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-23 | minor | The behaviour tests' new place |
| 2026-10-22 | minor | Math rendered (#18) |
| 2026-10-22 | minor | Mermaid diagrams rendered: flowchart, sequence, pie (#18) |
| 2026-10-22 | minor | Callout icons and folding, footnotes gathered in Reading view (#18) |
| 2026-10-22 | minor | Code highlighting and footnotes rendered (#18) |
| 2026-10-22 | minor | Callouts rendered (#18) |
| 2026-10-21 | minor | Milestone S: vault rows updated |
| 2026-10-21 | minor | Re-estimated after catalog 100%: ≈ 51% weighted depth; essentials lowered to ~70% (large vaults, outside changes) |
| 2026-10-21 | minor | Recent vaults (vault switcher); links follow renames; `[[` suggestions: wikilinks 40 → 55% |
| 2026-10-20 | minor | Tabs landed: mainstream gap now names split panes |
| 2026-10-20 | minor | Re-estimated after G4.1–G5.2 (rendered editor, vault shell, note management): ≈ 39% weighted depth |
| 2026-10-17 | major | First version |
