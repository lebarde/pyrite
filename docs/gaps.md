# Where Pyrite falls short of Obsidian 1.8.10

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-21 · **Change:** minor (tabs reopened, graph menus) · **Target:** Obsidian 1.8.10

The work list. One entry per shortfall, ranked by how much it stops a Obsidian 1.8.10 user from
switching (**B** = blocks the next stage: alpha now, then beta). Each says what's missing, the
evidence, who it hurts, an agent wall-clock estimate, and which parity document tracks it.
Agents: pick from the top, check open PRs first, and update this file and the parity doc when a
gap closes.

## Ranked

| # | Gap | B | Evidence | Impact | Hours | Doc |
|---|---|---|---|---|---|---|
| 1 | **Hand check of the alpha gate** | B | every row passes in automated tests and headless screenshots only | no person has used the desktop app on a real vault | ~2 | [roadmap.md](roadmap.md#alpha-gate-core-workflows) |
| 3 | **Images and embeds in the editor** | B | embeds (`![[note]]`) and Markdown images render as styled links | notes with pictures, transclusion | ~12 | [ui-parity.md](ui-parity.md) |
| 5 | **CSS theming and visual polish** | — | coherent CSS subset, vocabulary, variable tiers and accent/size/font settings done (T1–T4); no settings UI for them yet, two bundled font families, not yet compared side by side | first impression, comfort | ~10 | [theming.md](theming.md) |
| 6 | **Search pane and fuzzy ranking** | — | `search.global`, `search.tags` are commands without a pane; palette and switcher match substrings | finding notes in large vaults | ~15 | [ui-parity.md](ui-parity.md) |
| 7 | **More settings** | — | the settings window exists (`workspace.openSettings`: Editor, Files and links, Templates, Appearance; saved in `.pyrite/`); missing: fonts, CSS snippets, attachments folder, hotkeys | discoverability for non-agents | ~8 | [ui-parity.md](ui-parity.md) |
| 8 | **Properties view and tags pane** | — | `props.*` commands, frontmatter kept verbatim; no panel | metadata users | ~12 | [file-format-parity.md](file-format-parity.md) |
| 9 | **Split panes, pinned tabs** | — | tabs done (commands, tab bar, open in new tab, graph tabs, reopened with the vault); no split panes, no pinned tabs | multitasking | ~12 | [ui-parity.md](ui-parity.md) |
| 10 | **macOS, Windows and web builds** | — | only Linux built and run; engine and UI crates compile for wasm32 (`cargo xtask wasm`), no web app | users on other platforms | ~20 | [ROADMAP.md](../ROADMAP.md) |
| 11 | **Graph view, the rest** | — | global and local graph done (filters, folder colours, animated layout, SVG export, zoom commands, note menus, graph tabs, time-lapse); no force sliders, search-query colour groups, local graph in the sidebar | visual links | ~8 | [ui-parity.md](ui-parity.md) |
| 12 | **Canvas** | — | not started | infinite board | ~40 | [parity-checklist.md](parity-checklist.md) |
| 13 | **PDF export** | — | `file.exportPdf` missing | sharing | ~20 | [parity-checklist.md](parity-checklist.md) |
| 14 | **Extensions and the Obsidian plugin bridge** | — | designed only ([extensions.md](extensions.md)) | the plugin ecosystem | ~465 | [extensions.md](extensions.md) |

## By kind

- **Editor and Markdown:** #2, #3, #5
- **Vault, links and navigation:** #1, #4, #6, #9
- **Metadata and visualizations:** #8, #11, #12
- **Platform and ecosystem:** #7, #10, #13, #14

## Closed

| Gap | Closed by |
|---|---|
| Local vault storage and index | M1, G5.1 (index kept current), G5.2 (vault picker) |
| Wikilinks and backlinks engine | M1.4–M1.5, G4.4 (follow at the position), G5.1 (hashed resolution, backlinks panel) |
| Quick Switcher and command palette | M3.1, G4.3 (palette fixes), G5.1 (switcher in the desktop app) |
| Markdown source and rendering | G4.1 (lossless), G4.2 (render runs), G4.3 (rendered editor), G4.5 (tables) |
| File explorer sidebar | G5.1 (tree), G5.2 (create, rename, delete) |
| `[[` suggestions while typing | 2026-10-21: `link.suggest`, `link.completeWikilink`, the list under the caret; headings and aliases after `#` / `\|` left |
| Graph view (global and local) | 2026-10-21: `graph.openGlobal` (`Mod+G`), `graph.openLocal`, `graph.data`, `graph.exportSvg`; force layout in `engine::graph_view`, drawn live in the app |
| Renaming a note updates its links | 2026-10-21: `file.rename` and `vault.moveFile` (notes and folders) rewrite the wikilinks and embeds to what moved (`engine::relink`); Markdown links left |

## Revision history

| Date | Change | Summary |
|---|---|---|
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
