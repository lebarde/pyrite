# Where Pyrite falls short of Obsidian 1.8.10

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-20 · **Change:** minor (G5.2: note management) · **Target:** Obsidian 1.8.10

The work list. One entry per shortfall, ranked by how much it stops a Obsidian 1.8.10 user from
switching (**B** = blocks the next stage). Each says what's missing, the evidence, who it hurts,
an agent wall-clock estimate, and which parity document tracks it. Agents: pick from the top,
check open PRs first, and update this file and the parity doc when a gap closes.

## Ranked

| # | Gap | B | Evidence | Impact | Hours | Doc |
|---|---|---|---|---|---|---|
| 1 | **Local Vault storage & index** | B | [parity-checklist.md](parity-checklist.md) | essential workflows (G5.1 index, G5.2 picker done) | ~1 | [roadmap.md](roadmap.md) |
| 2 | **Wikilinks & Backlinks engine** | B | [parity-checklist.md](parity-checklist.md) | core knowledge graph (G5.1: hashed resolution, backlinks panel; left: unlinked mentions, rename updates links) | ~10 | [behavior-parity.md](behavior-parity.md) |
| 3 | **Quick Switcher & Command Palette** | B | [parity-checklist.md](parity-checklist.md) | primary navigation (G5.1: both in the desktop app; left: fuzzy ranking) | ~4 | [ui-parity.md](ui-parity.md) |
| 4 | **Markdown AST & GFM rendering** | B | [file-format-parity.md](file-format-parity.md) | note editing & reading (G4.1 lossless source, G4.2 render runs + CSS themes, G4.3 rendered editor done; G4.4 clicks + layout cache, G4.5 tables done; next: images and embeds) | ~6 | [file-format-parity.md](file-format-parity.md) |
| 5 | **File Explorer sidebar** | B | [ui-parity.md](ui-parity.md) | file browsing (G5.1 tree, G5.2 create/rename/delete menus done; left: drag and drop, rename updates links) | ~5 | [ui-parity.md](ui-parity.md) |
| 6 | **YAML Frontmatter properties** | — | [file-format-parity.md](file-format-parity.md) | metadata | ~15 | [file-format-parity.md](file-format-parity.md) |
| 7 | **Tags & Full-vault search** | — | [parity-checklist.md](parity-checklist.md) | search & organization | ~20 | [behavior-parity.md](behavior-parity.md) |
| 8 | **Split panes & Tab workspaces** | — | [ui-parity.md](ui-parity.md) | multitasking | ~20 | [ui-parity.md](ui-parity.md) |
| 9 | **Graph view (local & global)** | — | [parity-checklist.md](parity-checklist.md) | visual links | ~30 | [roadmap.md](roadmap.md) |
| 10 | **Canvas view** | — | [parity-checklist.md](parity-checklist.md) | infinite board | ~40 | [roadmap.md](roadmap.md) |

## By kind

- **Core Vault & Links gaps:** #1, #2
- **Navigation & UI gaps:** #3, #5, #8
- **Markdown & Formats gaps:** #4, #6
- **Search & Graph gaps:** #7, #9, #10

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-20 | minor | G5.2: note management, picker |
| 2026-10-20 | minor | G5.1: explorer, switcher, backlinks done in the desktop app |
| 2026-10-20 | minor | G4.5: tables |
| 2026-10-20 | minor | G4.3: rendered editor |
| 2026-10-20 | minor | G4.2: render runs and CSS themes |
| 2026-10-20 | minor | G4.1: lossless Markdown source |
| 2026-10-17 | major | First version |
