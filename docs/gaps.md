# Where Pyrite falls short of Obsidian 1.8.10

> **Last reviewed:** 2026-10-21 · **Last updated:** 2026-10-21 · **Change:** minor (review after catalog 100%: new gaps #15–#22, re-ranked) · **Target:** Obsidian 1.8.10

The work list. One entry per shortfall, ranked by how much it stops a Obsidian 1.8.10 user from
switching (**B** = blocks the next stage: alpha now, then beta). Each says what's missing, the
evidence, who it hurts, an agent wall-clock estimate, and which parity document tracks it.
Agents: pick from the top, check open PRs first, and update this file and the parity doc when a
gap closes.

## Ranked

The order is the work order. Numbers are stable ids, not ranks: closed gaps keep their number
(#2, #3, #4 are closed) and new ones take the next free number.

| # | Gap | B | Evidence | Impact | Hours | Doc |
|---|---|---|---|---|---|---|
| 1 | **Hand check of the alpha gate** | B | every row passes in automated tests and headless screenshots only; the owner starts testing on 2026-10-21 | no person has used the desktop app on a real vault | ~2 | [roadmap.md](roadmap.md#alpha-gate-core-workflows) |
| 15 | **Large vaults open in minutes** | B | measured 2026-10-21 (release, synthetic notes of 40 lines): 1,000 notes 5.8 s, 5,000 notes 5 min 43 s; quadratic `LinkGraph::index_note` ([BUGS.md](../BUGS.md)); `vault.open` runs on the UI thread | anyone with a real vault (often over 1,000 notes) | ~3 | [architecture.md](architecture.md#the-vault-index) |
| 16 | **Changes made outside Pyrite** | B | no file watching, no check of the file's date before a save: autosave can overwrite a note changed by git, a sync tool or another editor ([BUGS.md](../BUGS.md)); the index ignores outside changes until the vault reopens | data loss for users who sync or use git | ~6 | [file-format-parity.md](file-format-parity.md) |
| 17 | **Refactoring R1–R3** | — | the active tab is swapped in and out of `Session`'s fields; command traits read from id prefixes; free-text parameters ([refactoring.md](refactoring.md)) | every new kind of tab, more panes (#9) and extensions (#14) cost more until it's done | ~20 (R1 ~8) | [refactoring.md](refactoring.md) |
| 18 | **Markdown rendering, the rest** | — | lossless source, inline syntax, tables, embeds done; `$math$` and `[^footnotes]` recognised but not rendered; no callouts (`> [!note]`), Mermaid, code syntax highlighting, footnote definitions | notes written in Obsidian look wrong | ~30 | [target-app-parity.md](target-app-parity.md) |
| 21 | **File recovery** | — | atomic saves and `.trash/` only; no snapshots of earlier versions (Obsidian's File recovery) | undoing a mistake after the app closed | ~5 | [file-format-parity.md](file-format-parity.md) |
| 5 | **CSS theming and visual polish** | — | coherent CSS subset, vocabulary, variable tiers and accent/size/font settings done (T1–T4), fonts in the settings; two bundled font families, not yet compared side by side | first impression, comfort | ~8 | [theming.md](theming.md) |
| 6 | **Search, the rest** | — | search pane with a query language (words, phrases, exclusions, path:, file:, tag:), fuzzy palette and switcher done; no regex, `line:`/`section:` operators, search-and-replace across files, saved searches | power search | ~6 | [ui-parity.md](ui-parity.md) |
| 7 | **More settings** | — | the settings window exists (General, Editor, Full screen, Files and links with the attachments folder, Templates, Graph, Appearance with fonts; saved in `.pyrite/`); missing: CSS snippets list, hotkeys | discoverability for non-agents | ~5 | [ui-parity.md](ui-parity.md) |
| 8 | **Properties, the rest** | — | properties panel (edit, add, remove) and tags pane done; no typed properties (dates, checkboxes, lists as chips), no properties in the note itself | metadata users | ~6 | [file-format-parity.md](file-format-parity.md) |
| 9 | **Pane layout, the rest** | — | tabs, graph and canvas tabs, two panes (split right or down), tabs reopened with the vault done; no pinned or stacked tabs, no tab bar per pane, no more than two panes, no dragging tabs between panes; do after R1 (#17) | multitasking | ~8 | [ui-parity.md](ui-parity.md) |
| 19 | **Navigation, the rest** | — | no bookmarks, page preview on hover, outgoing-links panel, unlinked mentions, random note; Markdown-style links not rewritten on rename | moving around a large vault | ~12 | [ui-parity.md](ui-parity.md) |
| 20 | **Editor, the rest** | — | no slash commands, multiple cursors, moving lines up/down, spell check, drag and drop of text | writing comfort | ~20 | [behavior-parity.md](behavior-parity.md) |
| 10 | **macOS, Windows and web builds; packaging** | — | only Linux built and run; engine and UI crates compile for wasm32 (`cargo xtask wasm`), no web app; no application icon ([BUGS.md](../BUGS.md)), no package, no release (owner's call) | users on other platforms | ~20 | [ROADMAP.md](../ROADMAP.md) |
| 11 | **Graph view, the rest** | — | global and local graph done (filters, folder colours, animated layout, SVG export, zoom commands, note menus, graph tabs, time-lapse); no force sliders, search-query colour groups, local graph in the sidebar | visual links | ~8 | [ui-parity.md](ui-parity.md) |
| 12 | **Canvas, the rest** | — | boards in the JSON Canvas format (text, note, picture, link and group cards; arrows with labels; colours; undo), drawn and edited in the app, every change a command; no Markdown rendering inside text cards, no arrow editing beyond delete, no card colour picker in the window, no embedded web pages | visual thinking | ~10 | [ui-parity.md](ui-parity.md) |
| 13 | **PDF export, the rest** | — | `file.exportPdf`: A4/Letter, typography of Reading view, fonts embedded, text searchable; no pictures, tables as text, no page numbers or margins setting | sharing | ~5 | [file-format-parity.md](file-format-parity.md) |
| 22 | **Catalog breadth** | — | the catalog lists 79 features, all covered; Obsidian 1.8.10 has many more (the gaps #18–#21 among them). Extending it by black-box observation lowers the coverage percentage and the `PARITY_FLOOR` with it (expected, agreed by the owner) | the 100 % overstates parity | ~4 | [parity-checklist.md](parity-checklist.md) |
| 14 | **Extensions and the Obsidian plugin bridge** | — | designed only ([extensions.md](extensions.md)); R2 and R3 (#17) first | the plugin ecosystem | ~465 | [extensions.md](extensions.md) |

## By kind

- **Data safety and performance:** #15, #16, #21
- **Code health:** #17
- **Editor and Markdown:** #5, #18, #20
- **Vault, links and navigation:** #1, #6, #9, #19
- **Metadata and visualizations:** #8, #11, #12
- **Platform and ecosystem:** #7, #10, #13, #14, #22

## Closed

| Gap | Closed by |
|---|---|
| Local vault storage and index | M1, G5.1 (index kept current), G5.2 (vault picker) |
| Wikilinks and backlinks engine | M1.4–M1.5, G4.4 (follow at the position), G5.1 (hashed resolution, backlinks panel) |
| Quick Switcher and command palette | M3.1, G4.3 (palette fixes), G5.1 (switcher in the desktop app) |
| Markdown source and rendering | G4.1 (lossless), G4.2 (render runs), G4.3 (rendered editor), G4.5 (tables) |
| Images and embeds in the editor (#3) | G6: pictures (`\|width`), embedded notes and sections, missing names; attachments folder, drop to attach |
| File explorer sidebar | G5.1 (tree), G5.2 (create, rename, delete) |
| `[[` suggestions while typing | 2026-10-21: `link.suggest`, `link.completeWikilink`, the list under the caret; headings and aliases after `#` / `\|` left |
| Graph view (global and local) | 2026-10-21: `graph.openGlobal` (`Mod+G`), `graph.openLocal`, `graph.data`, `graph.exportSvg`; force layout in `engine::graph_view`, drawn live in the app |
| Renaming a note updates its links | 2026-10-21: `file.rename` and `vault.moveFile` (notes and folders) rewrite the wikilinks and embeds to what moved (`engine::relink`); Markdown links left |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-21 | minor | Review after catalog 100%: large vaults (#15) and outside changes (#16) block beta; refactoring (#17), Markdown rendering (#18), navigation (#19), editor (#20), file recovery (#21), catalog breadth (#22) added; re-ranked; "By kind" fixed |
| 2026-10-21 | minor | #9, #12, #13 narrowed: split panes, canvas, PDF export landed (catalog 100%) |
| 2026-10-21 | minor | #3 closed (embeds); #6, #7, #8 narrowed (search pane, panels, settings) |
| 2026-10-21 | minor | #11: time-lapse |
| 2026-10-21 | minor | #9: tabs reopened with the vault; #11: zoom commands, note menus, graph tabs |
| 2026-10-21 | minor | #11 graph view landed (the rest: force settings, groups, sidebar local graph) |
| 2026-10-21 | minor | #2 (`[[` suggestions) and #4 (links follow renames) closed; #7: Files and links, Templates settings |
| 2026-10-20 | minor | #5 theming: T1–T4 landed, estimate lowered |
| 2026-10-20 | minor | Settings window landed (#7 now: more settings) |
| 2026-10-20 | minor | Tabs landed (#9 now: split panes, tabs restored on restart) |
| 2026-10-20 | minor | Re-ranked after G4–G5: five gaps closed, new ones listed (`[[` suggestions, images, rename links, theming, settings, platforms, extensions) |
| 2026-10-20 | minor | G5.2: note management, picker |
| 2026-10-20 | minor | G5.1: explorer, switcher, backlinks done in the desktop app |
| 2026-10-20 | minor | G4.5: tables |
| 2026-10-20 | minor | G4.3: rendered editor |
| 2026-10-20 | minor | G4.2: render runs and CSS themes |
| 2026-10-20 | minor | G4.1: lossless Markdown source |
| 2026-10-17 | major | First version |
