# Where Pyrite falls short of Obsidian 1.8.10

> **Last reviewed:** 2026-10-23 · **Last updated:** 2026-11-10 · **Change:** minor (#26: Vim done) · **Target:** Obsidian 1.8.10

The work list. One entry per shortfall, ranked by how much it stops a Obsidian 1.8.10 user from
switching (**B** = blocks the next stage: beta now; alpha reached on 2026-11-04). Each says what's missing, the
evidence, who it hurts, an agent wall-clock estimate, and which parity document tracks it.
Agents: pick from the top, and update this file and the parity doc when a gap closes.

## Ranked

The order is the work order. Numbers are stable ids, not ranks: closed gaps keep their number
(#1, #2, #3, #4, #5, #6, #7, #8, #9, #11, #12, #18, #19, #20, #28 are closed) and new ones take the next free number.

| # | Gap | B | Evidence | Impact | Hours | Doc |
|---|---|---|---|---|---|---|
| 10 | **macOS, Windows and web builds; packaging** | — | `cargo xtask package` makes every package and GitHub's workflows run it ([packaging.md](packaging.md)): Linux `.tar.gz`, `.deb`, `.rpm`, AppImage for x86_64, aarch64, i686, armv7 and riscv64 (x86_64's installed and run in containers of Debian, Ubuntu and Fedora), FreeBSD `.tar.gz`, Windows `.zip` and an installer for x86_64, aarch64 and i686 (the installer tried under Wine), a macOS `.dmg` for both processors, the web app's files, the sources; tests in CI on each. Left: the Windows window tried by hand (the owner, soon), the first run of the workflows on GitHub, signing (owner's call), Flatpak and the distributions' own channels, macOS not supported in this version | users on other platforms | ~8 | [packaging.md](packaging.md) |
| 13 | **PDF export, the rest** | — | `file.exportPdf`: A4/Letter, typography of Reading view, fonts embedded, text searchable, code in colour, callouts (with their icons), tasks' boxes, footnotes, math, Mermaid, pictures, page numbers, tables; no margins or landscape setting | sharing | ~2 | [file-format-parity.md](file-format-parity.md) |
| 23 | **Code review of 2026-10-23, the rest** | — | measured (`cargo xtask bench`, `cargo xtask stats --comments --functions`) and performance done (R5: every frame within budget on 20,000 notes, 200,000 lines, 10,000 cards, 100 tabs; [performance.md](performance.md)); quick wins done (R6), the eleven longest functions cut (R7), crate narratives and a tour of the code begun (R8, [tour.md](tour.md)); left: the other long functions and the crate boundaries (R7), the rest of the explanations (R8) | the code's shape and its transmission | ~12 | [refactoring.md](refactoring.md) |
| 22 | **Catalog breadth** | — | widened on 2026-11-09 from public documentation to 209 features (52.2 % covered, `PARITY_FLOOR` lowered with it, as agreed by the owner); left: confirm the rows by black-box observation of Obsidian 1.8.10 | the percentage rests on documentation, not on observation | ~4 | [obsidian-inventory.md](obsidian-inventory.md) |
| 26 | **Editing commands and editor settings** | — | Vim done (2026-11-10, [keymaps.md](keymaps.md)): modes (normal, insert, visual, line, block, replace), motions, operators, text objects, registers, `.`, search, the command line, marks, jumps, macros, the screen's lines and rows; left of Vim: search highlighting, a `.vimrc`; Helix and Emacs on the same parts wait a long while (owner's decision); right-to-left text waits for a shaping engine; folds have no arrows in the margin | everyday writing | ~2 now (Vim's rest); Helix and Emacs ~8, later | [obsidian-inventory.md](obsidian-inventory.md#editing-gap-26) |
| 27 | **Links and navigation** | — | left: a running window doesn't take a `pyrite://` link (each opens a new one), the scheme is registered on Linux only, `overwrite` and `append` are refused on purpose | moving through a vault | ~4 | [obsidian-inventory.md](obsidian-inventory.md#links-and-navigation-gap-27) |
| 25 | **Core plugins left** | — | Note Composer's merge, Workspaces, Unique notes, Slides, Audio recorder, daily note settings, Format converter, plugin switches | what a mainstream user turns on | ~30 | [obsidian-inventory.md](obsidian-inventory.md#core-plugins-left-gap-25) |
| 29 | **Search options** | — | no sort, explanation, collapse, context, copy or recent searches around the query language | finding notes | ~6 | [obsidian-inventory.md](obsidian-inventory.md#search-gap-29) |
| 30 | **Canvas, the next layer** | — | no duplicate, align, arrange, snap, card converted to a file, PNG export | boards | ~15 | [obsidian-inventory.md](obsidian-inventory.md#canvas-gap-30) |
| 31 | **Media in notes** | — | audio, video and PDF are attachments nothing shows; pictures have no tab of their own; external pictures aren't fetched | notes with media | ~60; dependencies are the owner's | [obsidian-inventory.md](obsidian-inventory.md#media-gap-31) |
| 24 | **Bases** (after 1.8.10; reserved for later, owner's request) | — | absent: `.base` files, table, cards, list and kanban views, filters, formulas, groups, summaries (`LATER` in the catalog, not counted in the percentage) | database-like views, the most visible feature Obsidian gained since the target | ~120 | [obsidian-inventory.md](obsidian-inventory.md#bases-after-1810-owners-request-reserved-for-later) |
| 32 | **Services around the app** (owner's decisions) | — | Sync, Publish, Web viewer, Importer, Web Clipper, mobile apps: each needs a decision before it is work | users of these services | — | [obsidian-inventory.md](obsidian-inventory.md#services-and-ecosystem-gaps-14-32) |
| 14 | **Extensions and the Obsidian plugin bridge** | — | designed only ([extensions.md](extensions.md)); R2 and R3 done (#17) | the plugin ecosystem | ~465 | [extensions.md](extensions.md) |

## By kind

- **Data safety and performance:** none open (#15, #16, #21 closed)
- **Code health:** #23 (#17 closed)
- **Editor and Markdown:** #26, #31 (#18, #20 closed)
- **Vault, links and navigation:** #27, #29 (#19, #28 closed)
- **Metadata and visualizations:** #24, #30 (#11, #12 closed)
- **Platform and ecosystem:** #10, #13, #14, #22, #25, #32

## Closed

| Gap | Closed by |
|---|---|
| File explorer and file settings (#28) | 2026-11-10: several files selected (Alt+click, Shift+click; `files.select`) and dragged onto a folder (`files.moveDragged`, their links following), Expand and Collapse All, Auto-reveal, Open to the Right, Open in Default App, Show in System Explorer from the window, excluded files (out of search, the graph, unlinked mentions and replace; last in the Quick Switcher and link suggestions), Deleted files (the vault's `.trash`, the system's trash, for good), Confirm file deletion, Show all file types, Override config folder (this device's, kept in the user's cache folder), Rebuild Vault Cache. Left out: Windows' Recycle Bin (refused there); on macOS the Finder's Put Back doesn't know Pyrite's deleted files |
| Canvas, the rest (#12) | 2026-11-06: a card's or an arrow's colour in the board's menu (`canvas.setColor`), arrows edited (label, ends, direction, an end dragged to another card: `canvas.editArrow`), several cards selected (Shift+click, Shift+drag a box), moved and removed at once as one undo step. Left out: web pages can't be embedded, egui has no browser engine: a link card stays a link that opens in the browser |
| Graph view, the rest (#11) | 2026-11-06: forces and display (node size, link thickness, text fade, arrows) kept with the vault, colour groups by search (the search pane's language, the first group wins), a local graph in the right panel. Left out: a tag's dot takes no group colour; the local graph in the panel has no filters of its own |
| Markdown rendering, the rest (#18) | 2026-11-06: the rest of Mermaid: user journeys, timelines, mind maps, Git graphs, quadrant charts, requirement, C4, Sankey and XY charts, in Live Preview, Reading view, the PDF and SVG. Left out: Git graphs and XY charts always drawn one way (`TB`, `horizontal`), C4's layout hints (`Rel_U`…) and styling, icons in mind maps |
| Editor, the rest (#20) | 2026-11-06: moving lines, slash commands, multiple cursors, the selection dragged, spell check (`spell.*`: Hunspell dictionaries read by `spellbook`, those of the system or downloaded after a warning; several at once; misspelled words under a wavy line, corrections and Add to Dictionary on a right click; measured on French: 25 ms to load, 5 µs a word, 10 to 250 ms a suggestion list, on another thread). Left out: Ignore for a note, the added words' list in the settings, a dictionary removed from the window; copy and cut with several cursors take the main selection |
| Navigation, the rest (#19) | 2026-11-06: page preview (`link.preview`: a note, a section, a block, a picture, shown read-only in a popover; on hovering a link in Reading view, with Mod in a note being edited, on the rows of the panels and the graph's dots; from the keyboard on the link under the caret), bookmark groups (read from a vault's Obsidian list, nested, folded, dragged; `bookmark.addGroup`, `bookmark.move`'s `place`). Left out: the settings to choose where a preview needs Mod; a folded group is forgotten when the window closes; removing a group keeps what it holds |
| Pane layout, the rest (#9) | 2026-11-05: pinned tabs (`workspace.togglePin`: never closed by accident, what opens from them opens in a new tab), stacked tabs (`workspace.toggleStacked`: strips on either side of the tab shown, not Obsidian's sliding panes), tabs dragged along a bar, into another pane or to a pane's side (`workspace.moveTab`), panes reopened with the vault with their sizes, stacks and pins. Left out: tabs or panes in a separate window |
| Properties, the rest (#8) | 2026-11-05: typed properties (text, list, number, checkbox, date, date and time, tags, aliases), a name's type kept for the vault in `.pyrite/types.json` (Obsidian's `types.json` read when there is none), a field of its type in the panel and on top of the note, a calendar, lists as pills, Properties in document (visible, hidden, source), every name of the vault, frontmatter tags counted as tags. Left out: reordering by drag, weekday names in the calendar, links in the middle of a text value |
| More settings (#7) | 2026-11-05: Settings › CSS snippets (the files of `.pyrite/snippets/`, a switch each; read again on Reload, not watched), Settings › Hotkeys (one key per command, kept with the vault as in Obsidian; Obsidian's `hotkeys.json` isn't read; a view's keys (Escape, the graph's + − 0, Mod+1…9) are declared on their commands, `Binding`, and aren't the user's to change; the board's, the time-lapse's and a table's stay the window's, as they depend on what it alone knows) |
| Search, the rest (#6) | 2026-11-05: the query language, replace across the vault (`search.replaceAll`, beyond Obsidian 1.8.10), saved searches (bookmarks), embedded searches (a ` ```query ` fence lists the notes, by name; Obsidian's options of the block aren't read, the PDF shows its text) |
| CSS theming and visual polish (#5) | 2026-11-05: CSS subset, variable tiers, a theme for each scheme, polish pass (owner's review), the system's fonts in the settings; a theme naming a system family and the PDF keep the bundled fonts ([theming.md](theming.md)) |
| Hand check of the alpha gate (#1) | 2026-11-04: the owner's hand use since 2026-10-21, its bugs fixed (`bugs/CORRIGÉ_*`); alpha |
| Local vault storage and index | M1, G5.1 (index kept current), G5.2 (vault picker) |
| Wikilinks and backlinks engine | M1.4–M1.5, G4.4 (follow at the position), G5.1 (hashed resolution, backlinks panel) |
| Quick Switcher and command palette | M3.1, G4.3 (palette fixes), G5.1 (switcher in the desktop app) |
| Markdown source and rendering | G4.1 (lossless), G4.2 (render runs), G4.3 (rendered editor), G4.5 (tables) |
| Images and embeds in the editor (#3) | G6: pictures (`\|width`), embedded notes and sections, missing names; attachments folder, drop to attach |
| File explorer sidebar | G5.1 (tree), G5.2 (create, rename, delete) |
| `[[` suggestions while typing | 2026-10-21: `link.suggest`, `link.completeWikilink`, the list under the caret; headings and aliases after `#` / `\|` left |
| Graph view (global and local) | 2026-10-21: `graph.openGlobal`, `graph.openLocal`, the cycle `graph.cycleNext` (`Mod+G`), `graph.data`, `graph.exportSvg`; force layout in `engine::graph_view`, drawn live in the app |
| Large vaults (#15) | 2026-10-21 S1: incremental index, every note known before links resolve; 5,000 notes open in 0.49 s (were 5 min 43 s) |
| Changes made outside Pyrite (#16) | 2026-10-21 S2: file stamps, a save never overwrites an outside change (`file.resolveConflict`: mine, disk, both), `vault.refresh` when the window gets the focus back |
| File recovery (#21) | 2026-10-21 S3: snapshots on save in the user's cache folder, Open Local History, restore as an undoable edit |
| Performance on colossal data (#23, R5) | 2026-10-23: every frame of the window within 16 ms on a vault of 20,000 notes, a note of 200,000 lines (was 70–100 ms, 5–7 s to open it), a canvas of 10,000 cards, 100 tabs; the file explorer no longer reads the vault at every frame |
| Renaming a note updates its links | 2026-10-21: `file.rename` and `vault.moveFile` (notes and folders) rewrite the wikilinks and embeds to what moved (`engine::relink`); Markdown links left |
