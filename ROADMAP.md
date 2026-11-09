# Pyrite roadmap

**Stage: alpha** (the owner's call, 2026-11-04) · every row of [the alpha gate](docs/roadmap.md#alpha-gate-core-workflows) passes in automated tests and in the owner's hand use since 2026-10-21; the work goes towards beta

> **Last reviewed:** 2026-10-23 · **Last updated:** 2026-11-09 · **Change:** minor (the owner's decision: a new version) · **Target:** Obsidian 1.8.10

Pyrite aims for complete parity with Obsidian 1.8.10, then goes further on speed, openness and
agent control. This page is the summary; the assessment is
[`docs/target-app-parity.md`](docs/target-app-parity.md), the work list is
[`docs/gaps.md`](docs/gaps.md), and milestones and the current focus are in
[`docs/roadmap.md`](docs/roadmap.md).

## Bugs

Reported in **[bugs/](bugs/)**, one file per bug ([how](bugs/README.md)); a fixed bug's file
is renamed `CORRIGÉ_…` in the commit that fixes it (cause and regression test in its message, copied at the end of the file). Open on
2026-10-22: the mobile apps and the semantic graph ideas (kept for later). The application icon
(the owner's `assets/pyrite.svg`), the system's folder dialog and the window kept maximized
under Wayland (confirmed by the owner) are done. No known bug blocks beta.


## A new version (the owner's decision, 2026-11-09)

The objectives change, so Pyrite moves to a new version. Its name and number (alpha, beta or another stage) are the owner's call and are not chosen yet: until then the workspace stays at 0.5.0, stage alpha.

The parity percentage falls with this change, and that is intended: 100 % measured a catalog of 79 features, 52.2 % measures one of 209. It is the new baseline, and `PARITY_FLOOR` rises again from there.

Once the project is ready, the owner starts a new working session from a clean context, to implement the features of the [inventory](docs/obsidian-inventory.md). That session starts from [`AGENTS.md`](AGENTS.md), this page and [gaps.md](docs/gaps.md). Still open for the owner: the version's name and number, and the order below, which is the agent's proposal and has not been confirmed.

## Planned next

The [inventory](docs/obsidian-inventory.md) of 2026-11-09 widened the catalog: what Obsidian has and Pyrite doesn't is now listed and ranked. In the order of [gaps.md](docs/gaps.md):

1. The owner's bug reports ([bugs/](bugs/)).
2. Towards beta: the depth gaps are done; other platforms (#10).
3. Other platforms (#10), then the extension prototype X0 (#14), now that R1–R3 are done.
4. The widened catalog (milestone P): editing and settings (#26), links and navigation (#27), files (#28), then core plugins (#25), search (#29), canvas (#30), media (#31).
5. Later: Bases (#24), which Obsidian gained after 1.8.10.

## Headline numbers (2026-10-22, evening)

| Number | Value | Kind |
|---|---|---|
| Catalog coverage | 52.2% (109 / 209, widened on 2026-11-09) | measured (`cargo xtask parity`); the catalog's rows come from public documentation; depth varies: see [gaps.md](docs/gaps.md) |
| Feature depth (weighted) | ~52% | estimated ([method](docs/target-app-parity.md#method)), ±10 points |
| Ready for real work | ~70% (essentials), ~50% (mainstream) | estimated ([readiness](docs/target-app-parity.md#readiness-numbers)) |
| Commands / tests / code | 202 commands, 357 tests, 46.7k lines of Rust (11 crates) | measured (`cargo xtask stats`) |
| Editor frame, idle | 0.27 ms at 2,000 lines, 6.8 ms at 20,000 (release, headless) | measured once (G4.4, scratch harness); no benchmark in CI yet |
| Opening a vault | 1,000 notes 0.12 s, 5,000 notes 0.49 s (was 5 min 43 s before S1) | measured once (2026-10-21, release, `pyrite-cli run --vault`, synthetic notes of 40 lines with links and tags); `indexing_thousands_of_notes_is_fast` bounds it in CI |
| Alpha | reached on 2026-11-04 (the owner's call, after two weeks of hand use) | — |
| Remaining to beta | none of the depth gaps left: #10 and the owner's call ([gaps.md](docs/gaps.md)) | estimated (sum of the gaps' hours) |

"Measured" numbers come from a tool and can be re-run; "estimated" numbers say how they were
estimated. Never present an estimate as a measurement.

## By dimension

| Dimension | Parity | Hours to full | Doc |
|---|---|---|---|
| Features (depth) | ~52% | ~442 h | [target-app-parity.md](docs/target-app-parity.md) |
| Behaviour and UI fidelity | ~20% (not yet compared side by side) | ~200 h | [behavior-parity.md](docs/behavior-parity.md) · [ui-parity.md](docs/ui-parity.md) |
| File formats | ~55% (Markdown byte-exact, frontmatter partial, JSON Canvas, attachments, PDF export; outside changes detected, snapshots) | ~70 h | [file-format-parity.md](docs/file-format-parity.md) |
| Theming | coherent CSS subset (property table, `calc()`, `color-mix()`, `:is()`/`:not()`, `::selection`, `vertical-align`), code tokens (`--code-*`), vocabulary checked, accent/font/size settings, light/dark, saved per vault | ~10 h (milestone T: settings UI, more fonts, side-by-side look) | [theming.md](docs/theming.md) |
| Stability | zero panics in tests; panic-free lint gates; outside changes never overwritten; snapshots of earlier versions (File recovery) | ongoing | [gaps.md](docs/gaps.md) |
| Performance | editor frame measured; vault opening linear (5,000 notes in 0.49 s); startup not measured yet | ongoing | [architecture.md](docs/architecture.md) |
| Platforms | Linux built and run; Windows cross-built, all tests under Wine; macOS type-checked (aarch64, x86_64), not linked or run; web app in `apps/pyrite-web`, run in Chromium | ~20 h | [gaps.md](docs/gaps.md) |
| Code health | layered, panic-free, one command registry; tabs are values and panes a tree (R1); command traits are flags (R2); typed parameters (R3); long files split (R4); every frame within budget on colossal data (R5, [performance.md](docs/performance.md)); quick wins (R6); R7 under way (six longest functions cut); left: the rest of R7, R8 transmission | ~12 h | [refactoring.md](docs/refactoring.md) |
| Agent control | beyond Obsidian 1.8.10: every command from the CLI, the control channel and MCP, themes and rendering included | — | [mcp.md](docs/mcp.md) |
| Extensions (WASM) and Obsidian plugin bridge | 0% (designed) | ~465 h (X0–X5) | [extensions.md](docs/extensions.md) |

## Progress log

| Date | What landed |
|---|---|
| 2026-11-09 | **A new version decided** (the owner's call; name and number to come): the objectives change, the parity percentage falls with them and starts again from 52.2 % |
| 2026-11-09 | **Catalog widened** (#22): 209 features from public documentation, 52.2 % covered ([inventory](docs/obsidian-inventory.md)); a separate list for what came after 1.8.10, Bases first; gaps #24–#32, milestones P and B |
| 2026-11-09 | Owner's bug: `Mod+G` and `Mod+Shift+G` walk the note and its two graphs |
| 2026-11-09 | #10: Bash completion for both command lines (`--completions bash`: options, folders, `pyrite-cli`'s subcommands and command ids; `engine::completions`); the Nix package installs it and now holds `pyrite-cli` |
| 2026-11-06 | #23: the frame, the palette, the inline and TeX parsers and the graph's frame cut into steps; each main crate opens on its story, `docs/tour.md` follows a key press to the disk, `cargo doc` joins the gate |
| 2026-11-06 | #12 closed: card and arrow colours in the board's menu, arrows edited, ends dragged to other cards, several cards selected, moved and removed at once |
| 2026-11-06 | #11 closed: the graph's forces and display, colour groups by search, arrows, a local graph in the right panel |
| 2026-11-06 | #10: the web app (`apps/pyrite-web`, built by `trunk`: the same window on a canvas, a vault in `engine::memfs` kept in the browser's local storage); Windows cross-built, every test run under Wine; macOS type-checked; glyphs garbled by an atlas rebuilt after the first frames fixed |
| 2026-11-06 | #18 closed: the rest of Mermaid (journey, timeline, mindmap, gitGraph, quadrantChart, requirementDiagram, C4, sankey-beta, xychart-beta) |
| 2026-11-06 | #20 closed: spell check (`spell.*`, `spellbook`, Hunspell dictionaries of the system, or downloaded from a collection on GitHub after a warning: the owner's decision, Pyrite's only network use) |
| 2026-11-06 | #20: multiple cursors (`crate::cursors`: Alt+click, above and below, next occurrence; typing, deleting, Enter, paste, caret keys and inline formatting at each) and the selection dragged (`edit.moveSelection`) |
| 2026-11-06 | #20: slash commands (`/` at a word's start lists the commands that change the note, under the caret) |
| 2026-11-06 | #20: moving lines (`edit.moveLineUp`, `edit.moveLineDown`, Alt+Up, Alt+Down) |
| 2026-11-06 | Focus Mode has its own keys (the owner's request): F11 is full screen only, Mod+F11, Shift+F11 and Mod+Shift+F11 run `workspace.toggleFocusMode`; the setting that made F11 go to Focus Mode and `workspace.setFullscreenMode` are gone |
| 2026-11-06 | #19 closed: page preview (`link.preview`: a popover showing a note, a section, a block or a picture as in Reading view; on resting on a link, with Mod while writing and in the panels, or on the link under the caret from the palette) and bookmark groups (read from a vault's Obsidian list, nested, folded, dragged; `bookmark.addGroup`) |
| 2026-11-05 | #9 closed: tabs and panes. Pin a tab (`workspace.togglePin`), stack a pane's tabs (`workspace.toggleStacked`), drag a tab along a bar, into another pane or to a pane's side (`workspace.moveTab`); the panes come back with the vault, with their sizes, stacks and pins (`workspace.json`) |
| 2026-11-05 | #8 closed: typed properties. A name has a type for the whole vault (`props.setType`, `.pyrite/types.json`, Obsidian's `types.json` read when there is none), read off the value until chosen; a field of that type in the panel and on top of the note (Settings › Editor › Properties in document: visible, hidden, source; `props.setDisplay`): checkbox, date with a calendar, lists as pills, a warning on what no longer fits. `props.renameProperty`, `props.setSource`, `props.list`, `props.listAll`. Frontmatter read and written properly: lists hold commas, values are quoted when they need it, nested values kept as written; before, a list made here was written as `tags: a, b`, and `tags` in the frontmatter were not counted as tags |
| 2026-11-05 | #6 closed: embedded searches (` ```query ` fences: the notes found, in Live Preview and Reading view, a click opens one) |
| 2026-11-05 | #6: replace across the vault (`search.replaceAll`, `search.previewReplace`): what the search highlights, after a dialog that counts; each note's former text kept in File Recovery |
| 2026-11-05 | #5 closed: the system's fonts in the settings (`appearance.systemFonts`; a family's four styles, read only when chosen, the list made from each file's name and style without reading the file) |
| 2026-11-05 | #5: the explorer's sort orders (`files.setSort`: name, last change, creation), names sorted without regard to case; the palette's recent commands kept between sessions |
| 2026-11-05 | Writing Mermaid (owner's request): the diagram under its source while it is edited, as a `$$` formula; `diagram.insert` starts one from an example of its type (formatting bar, editor menu, palette) |
| 2026-11-05 | Markdown rendering (#18): Mermaid state, class, entity-relationship and Gantt diagrams, in Live Preview, Reading view, the PDF and the SVG export; the graph's model and layout shared by four syntaxes (`mermaid/graph.rs`) |
| 2026-11-04 | **Visual polish (#5, the owner's review of the screenshots)**: text in the middle of its line (CSS's half leading), inline code on the baseline in a box of its own, crisp table grids, boxes, bullets and icons centred and aligned; switches for on/off settings; the palette lists recent commands first; rendered backlinks and search results; code blocks without their fences in Live Preview, their language at the top right; icon buttons in the explorer, a framed search field, a legend and halos in the graph; the PDF draws tables, tasks' boxes and callouts' icons |
| 2026-11-04 | Theming (#5): Libertinus Serif as a text font in the window (it was the PDF's only); a `serif` family now paints in serif, not sans; the bundled fonts are in one place, included once in the binary |
| 2026-11-04 | **Theming (#5): a scheme and a theme for each**, as in Zed (owner's choice): light, dark or *Adapt to system* (the window tells the session the system's scheme as it changes), a light theme and a dark theme in Settings › Appearance, a theme going to the schemes its rules are for; older vault settings carried over |
| 2026-11-04 | Markdown rendering (#18): in Live Preview, a `$$` block being edited shows its formula under its source, as it will show (also in quotes, callouts and list items) |
| 2026-11-04 | Markdown rendering (#18): a tall inline formula (a matrix, `$$…$$` in a sentence) makes its line taller, as much above as below, so it no longer runs into the lines around it (screen and PDF); the vault switcher is as tall as Help and Settings (owner's request) |
| 2026-11-04 | Markdown rendering (#18): `$$` under a list item (`  $$`…), centred in the item in Live Preview, Reading view and the PDF (`math[].indent`); in the PDF, a formula in a quote or a callout is drawn in its frame |
| 2026-11-04 | **Beta work starts.** Markdown rendering (#18): `$$` formulas in quotes and callouts (`> $$`…`> $$`, each line at the same depth), drawn in the quote's or the callout's box in Live Preview, Reading view, `document.render` (`math[].quote`) and the PDF |
| 2026-11-04 | Owner's bugs: **temporary vaults**: `pyrite .` (or any folder) opens the vault the folder is in, else the folder as a temporary vault, where Pyrite writes nothing but the notes edited (`vault.open {"temporary": true}`: settings, tabs and bookmarks in memory, deleted notes in the user's cache folder, not in the recent vaults; the window says it is temporary, in every language); the settings window is larger, moves and resizes |
| 2026-11-04 | **Alpha** (the owner's call): the alpha gate passes in tests and in the owner's hand use since 2026-10-21; version 0.4.0. The work goes towards beta |
| 2026-11-03 | **i18n, step 3: 50 languages** — every European language (the EU's 24, Norwegian, Icelandic, Russian, Ukrainian, Belarusian, Serbian, Bosnian, Macedonian, Albanian, Catalan, Basque, Galician, Welsh, Irish, Luxembourgish, Turkish, Azerbaijani, Armenian, Georgian) and Kazakh, Chinese (Simplified, Traditional), Japanese, Korean, Vietnamese, Indonesian, Malay, Filipino. CLDR plural rules (up to six forms), locale detection (`zh_TW` → Traditional, `no`/`nn` → Bokmål), the system's CJK, Armenian or Georgian font when the language needs one. Not yet: right-to-left and shaped scripts (Arabic, Hindi, Bengali, Thai…) |
| 2026-11-03 | **i18n, step 2**: Spanish, Portuguese, German and Italian (`es.po`, `pt.po`, `de.po`, `it.po`, every entry of the French one; plural rules per language; key names `Strg`, `Umschalt`, `Mayús`, `Invio`…); Settings › General › Language offers them, `PYRITE_LANG` and the system's locale pick them |
| 2026-11-03 | **i18n, step 1: French** (owner's request): `pyrite-i18n` (L0, no dependency) reads gettext catalogs (`crates/i18n/locales/fr.po`, keyed by the English text; plural forms, contexts); the window (menus, palette, settings, dialogs, panels, status bar and its hints, key names: `Maj`, `Entrée`) and the command line (help, messages, the `commands` table) speak French; JSON, MCP and the control channel stay English. Settings › General › Language (`app.setLanguage`, `app.language`; saved for the user), `PYRITE_LANG`, else the system's (`sys-locale`). `cargo xtask i18n` and `every_text_the_window_shows_is_translated` keep the catalog complete. Not yet: the engine's error messages built with values, the PDF's own words |
| 2026-11-03 | Owner's bugs, tables: every border shows, the columns' too (a row stops at its last column) |
| 2026-11-03 | Owner's bugs, tables: Insert Table picks its size on a grid (formatting bar, editor menu, `Mod+Alt+T`); Backspace and Delete stay in their cell (an emptied cell lost its pipe); a right click in a table offers its rows and columns (insert, move, align, delete) and Delete table; a `+` under a table adds a row, at its right a column; `Alt+Enter` a row, `Alt+Shift+Enter` a column, shown in the status bar |
| 2026-10-23 | **R7** (code review, long functions) under way: `pdf::export` (509 lines), `Editor::show_view` (415), the layered and sequence Mermaid layouts (397, 320), the code highlighter (233) and the canvas pane (297) cut into named steps, outputs identical before and after (PDFs to the byte, diagram geometry, tokens); next steps in [refactoring.md](docs/refactoring.md) |
| 2026-10-23 | **R6** (code review, quick wins): the never-crash lints in the workspace's `Cargo.toml` once (33 copies before), checked by `cargo xtask layers`; code fences paired in one place (`model::line::fences`, four copies before); `.pure()` renamed `.keeps_document()` with what it guarantees; `find.find` without case found `abc` at the wrong offset after `İ` |
| 2026-10-23 | **Code review, performance** (R5, [performance.md](docs/performance.md)): `cargo xtask bench` measures the engine's commands and the window's frames on generated colossal data (20,000 notes and 200,000 links, a note of 200,000 lines, 10,000 canvas cards, 100 tabs); `cargo xtask stats --comments --functions`. Every frame was 70–100 ms, now within 16 ms: the editor lays out only the lines in view (`editor::structure`, `editor::heights`; the big note opens in 48 ms, was 5–7 s), the file explorer and the palette draw only their visible rows, the canvas indexes its cards, the graph's links are one mesh, the search pane waits for typing to pause. A bug: the file explorer read the whole vault from disk at every frame (read-only commands flagged as changing files). `search.global` 88 → 7 ms, unlinked mentions 790 → 95 ms, the graph's step 16 → 7 ms (`engine::parallel`). Next: R6–R8 ([refactoring.md](docs/refactoring.md)) |
| 2026-10-23 | Owner's bugs: **one title bar** (Pyrite draws its own frame: the panel toggles, the icon on a transparent ground, the tabs of the panes along the top, minimize / maximize / close as `window.*` commands, drag to move, edges to resize); the **ribbon** down the left side (new note, undo, redo, graph, Quick Switcher, daily note, new canvas, palette), kept when the left panel collapses; the left panel ends with a vault switcher, Help (`workspace.openHelp`) and Settings; canvas: Add media from vault (`canvas.addMedia`), large board buttons. `pyrite-cli commands` lists one command a line (`--json` for the schemas). Switching vaults closes the old vault's tabs (saved, back when it reopens) and opens the new one's. **R4**: the seven longest files split by job (`ui/lib.rs` 3,598 lines → 712, `render/math.rs`, `engine/tests_behavior.rs`, `ui/editor.rs`, `engine/pdf.rs`, `engine/graph_view.rs`, `render/code.rs`) |
| 2026-10-22 | **Markdown rendering** (#18): LaTeX math (`render::math`, our own TeX-subset layout, STIX Two Math), Mermaid diagrams (`render::mermaid`: flowchart, sequence, pie, pure Rust, `document.exportMermaid`), callout icons and click to fold (`format.toggleCalloutFold`), footnotes gathered in Reading view, code without fences in Reading view; the PDF prints all of it, code in colour, pictures and page numbers (#13). **R3 done** (#17): every command's parameters typed (`params!`), schemas in the CLI, MCP and the palette form. **Search** (#6): the full query language (`/regex/`, `OR`, groups, `line:` `block:` `section:` `task:` `match-case:` `[property:value]`). **Navigation** (#19): Markdown links are links (backlinks, graph, follow, rewritten on rename), linked and unlinked mentions with Link, an Outgoing links pane, bookmarks (the vault's Obsidian list read), random note. Panes resized by dragging (#9); a canvas's text cards rendered (#12) |
| 2026-10-22 | **Code syntax highlighting** (#18, `render::code`): a fence's language (Rust, C/C++, Java/Kotlin/C#, JavaScript/TypeScript, Go, Swift, Python, Ruby, Lua, shells, PowerShell, JSON, YAML, TOML, CSS, SQL, HTML/XML) cuts each line into keywords, strings, comments, numbers, literals, types, functions, variables and keys (`span.code-*`, `--code-*`), block comments and long strings carried from line to line; no dependency. **Footnotes**: `[^1]` shows its label raised (new CSS property `vertical-align`), `[^1]: …` shows "1. …" (`p.footnote-def`). Owner's bugs: the application icon is the owner's `assets/pyrite.svg` (drawn from the SVG by `ui::app_icon`); the vault picker opens the system's folder dialog first (`rfd`, the XDG portal on Linux); `pyrite --install-desktop` writes the desktop entry and icon that GNOME under Wayland needs to show the icon |
| 2026-10-22 | **R1 done**: the panes are a tree (`engine::panes`), as many as wanted (16 at most), each with its own tab bar; Next/Previous Tab cycle in the pane, a pane whose last tab closes goes, Open Link in Split opens a pane. **Callouts** (#18): `> [!type]` with Obsidian's types and aliases, titles, folded ones, a colour per type (`--callout-color`), in the editor, `document.render` and the PDF. Owner's bugs: a note's name refuses `/ \ : * ? " < > \|` as it is typed (it lost the new name); the window's state is kept under Wayland (it was never saved: no window position there); `--verbose` (or `PYRITE_VERBOSE=1`) on `pyrite` and `pyrite-cli` prints each command, its time and result |
| 2026-10-21 | R1 first half: a tab is one value (`tabs::Tab`), a failed command puts the whole tab and the layout back. bugs/Renommage.md: a Rename dialog (current name greyed, new name selected), the note's name on top as an editable H1 title (Settings › Show inline title), parameter forms instead of JSON for every command |
| 2026-10-21 | **Milestone S** (data safety and speed): the vault index is incremental and opens 5,000 notes in 0.49 s (was 5 min 43 s); changes made outside Pyrite are noticed by file stamps and never overwritten (keep mine, the other, or both; open notes reload and the index follows when the window gets the focus back: `vault.refresh`, `file.resolveConflict`); File recovery (snapshots on save in the user's cache folder, Open Local History, restore as an undoable edit, settings); renaming the open note is no edit. R2: command traits are `CommandSpec` flags. Owner's requests: right-click menu in the note (links, Format, Paragraph, Insert, clipboard); the window reopens full screen or maximized, on the active tab, each note at its caret; an application icon drawn in code (five designs proposed); bugs now one file each in `bugs/` |
| 2026-10-21 | Review after catalog parity 100%: vault opening measured (quadratic, filed as a bug), outside changes found unprotected, three bugs filed; gaps re-ranked with new ones (#15–#22: large vaults, outside changes, refactoring, Markdown rendering, navigation, editor, file recovery, catalog breadth); refactoring plan R1–R4 ([refactoring.md](docs/refactoring.md)); parity depth re-estimated (~51%) |
| 2026-10-21 | **Catalog parity 100%** (79 / 79): export to PDF (`engine::pdf`, written from ISO 32000-1: Reading-view typography, Liberation fonts embedded, searchable text), split panes (two panes, side by side or stacked), Canvas (JSON Canvas boards: text, note, picture, link and group cards, arrows, colours, undo; drawn and edited in the app, every change a command), Inspect Agent Control (the agents' channel and last requests) |
| 2026-10-21 | Core features: search pane (Mod+Shift+F; a query language: words, "phrases", -exclusions, path:, file:, tag:; hits highlighted, a click opens the note on the hit); fuzzy palette and Quick Switcher with command icons; tags pane (counts, nested tags), outline, properties panel (edit, add, remove); `[[note#` suggests headings, `[[note\|` aliases; embeds in the editor (pictures with `\|width`, embedded notes and sections, missing names; the `image` crate decodes), attachments folder setting and drop-to-attach (`file.addAttachment`); text and interface fonts in the settings; parity 92.4% |
| 2026-10-21 | Graph time-lapse (`graph.timelapse`, Obsidian's "Animate", made into a film): the vault grows again note after note in the order the notes were made (their `created` or `date` property, else the file's date; a copied vault with no dates grows out from its most linked note), each dot born out of the note it links to with a pop and a ring of light, its lines growing toward it, the month and the number of notes running on a bar you can scrub (Space pauses, Escape stops); agents get the order and dates as JSON, and `graph.exportSvg {"animate": true}` writes an animated SVG any browser plays; parity raised to 91.9% |
| 2026-10-21 | BUGS.md: F11 full screen, Normal or Focus Mode (Settings › Full screen: only the note; dim the other paragraphs, writing without deleting, typewriter scrolling; `workspace.toggleFullscreen`, `workspace.setFullscreenMode`, `focus.*`); the desktop window reopens maximized or at its place and size (`engine::window`, `window.json` in the user's cache folder) |
| 2026-10-21 | BUGS.md: the graph button opens the open note's local graph (depth setting, 2), else the vault's; Mod+click opens the vault's graph in a new tab (a tab can show a graph); without a vault the graph view shows what it will be; `graph.zoomIn/zoomOut/zoomToFit`; right-click a note (graph or explorer) for Open in new tab, Rename, Move file to…, Copy path (Pyrite URL, vault path, system path: `file.copyUrl`, `file.copyPath`, `file.copySystemPath`), Delete; every command has an icon (`engine::icons`, listed by `commands`) shown in the context menus; the open tabs come back with the vault (`.pyrite/workspace.json`, Settings › General) |
| 2026-10-21 | Graph view: the vault's notes as dots and their links as lines, laid out by a force simulation (`engine::graph_view`: Barnes–Hut repulsion, springs, gravity, cooling; deterministic) that unfolds live in the app; drag dots, pan, zoom around the pointer, hover lights a note's neighbourhood, click opens; global or local (follows the active note, depth 1–5), filters (path, tags, missing notes, orphans), one colour per top-level folder, all themed (`graph`, `node`, `link`); `graph.data` gives agents the laid-out graph as JSON and `graph.exportSvg` draws it with the theme's colours; parity raised to 91.3% |
| 2026-10-21 | `[[` suggestions: typing `[[` lists the vault's notes under the caret, ranked (name prefix, word prefix, contains, path), Up/Down/Enter/Tab/Escape; the shortest link is written and closed (`link.suggest`, `link.completeWikilink`, usable by agents) |
| 2026-10-21 | Templates: `tools.insertTemplate` lists the template folder's notes (the palette offers them) and inserts one at the caret, `{{title}}`, `{{date}}`, `{{time}}` and Moment-style `{{date:FORMAT}}` filled on the local clock (`engine::clock`, `chrono` for the zone offset), the template's properties merged; the daily note uses the local date (it was UTC); parity raised to 88.4% |
| 2026-10-21 | Links follow renames: `file.rename` and `vault.moveFile` (notes and whole folders) rewrite every wikilink and embed to what moved, target only, byte for byte elsewhere; notes open in tabs reload; the index follows a moved folder (it didn't). Vault options in `.pyrite/options.json`: "Automatically update internal links", "Default location for new notes" (vault, current folder, chosen folder) used by New Note and unresolved links, template folder and formats; settings window sections Files and links, Templates, with text fields |
| 2026-10-21 | BUGS.md « Vault par défaut »: the app and `pyrite-cli` (`run`, `serve`, `mcp` without roots) start in the last vault opened, kept in the user's cache folder (`~/.cache/pyrite/vaults.json`, `~/Library/Caches/Pyrite`, `%LOCALAPPDATA%\Pyrite`; `PYRITE_CACHE_DIR`); `--vault-here` opens the current folder, `--no-vault` none; `vault.recent`, `vault.openLast`, `vault.forget`; the vault picker lists the recent vaults first, "Switch vault" in the explorer; parity 87% |
| 2026-10-20 | BUGS.md: toolbar of icons (SVG paths in the code: new note, undo, redo, command palette, settings, reading view), formatting bar under the note (`formatbar`: inline styles, headings, quote, lists, code block, wikilink), settings window (`workspace.openSettings`, `Mod+,`) drawn from a description where each setting names its command, `appearance.toggleFormatBar` saved in the vault; palette, Quick Switcher and settings open through their commands; parity raised to 86.8% |
| 2026-10-20 | Tabs: `workspace.newTab` (`Mod+T`), `closeTab` (`Mod+W`), `closeOtherTabs`, `nextTab` / `prevTab` (`Ctrl+Tab`, `Mod+PageDown/PageUp`), `goToTab` (`Mod+1`…`Mod+9`), `reopenClosedTab` (`Mod+Shift+T`), `workspace.tabs`; `file.open` and `link.followLink` take `newTab` (Mod+click, middle click); each tab keeps its note, caret, undo history and scroll; a note is open in one tab at most; tab bar and empty tab themed by CSS; parity raised to 85.3% |
| 2026-10-20 | BUGS.md: `Mod+Left/Right` move by word, `Mod+Up/Down` by paragraph (`Shift` extends), `Mod+Backspace/Delete` delete a word (macOS: Option); following a link to a missing note creates it (at its path, else the vault root) |
| 2026-10-20 | T5: Two dark themes compiled into Pyrite, Nocturne (indigo, amber) and Ember (warm charcoal, coral), chosen with `appearance.setTheme {"builtin": …}`, listed by `appearance.listThemes`, saved in the vault by name |
| 2026-10-20 | T1–T4: Theming: a coherent CSS subset (every property inherits and resets as in CSS, values checked when read, `calc()`/`min()`/`max()`/`clamp()`, `color-mix()`, 148 colour names, `:is()`/`:where()`/`:not()`, `::selection`, per-side borders), the style tree as data (selectors that never match are warnings, the renderer and the UI tested against it), Pyrite's own variable tiers with colours derived from the accent, accent / text size / font settings over any theme (saved in the vault), `appearance.vocabulary`; one box painter in the UI |
| 2026-10-20 | Design note: WASM extension system and an Obsidian plugin bridge built on it, compatibility levels 1–4, open owner decisions, milestones X0–X5 ([extensions.md](docs/extensions.md)); prototype deferred until the extension system is scheduled |
| 2026-10-20 | G5.2: Note management: New Note creates `Untitled.md` in the vault, delete moves to `.trash/`, explorer context menus (new note/folder, rename, delete with confirmation), in-app vault picker (`vault.browse`), clipboard commands, sidebar toggles, daily note; parity raised to 80.9% |
| 2026-10-20 | G5.1: Vault shell in the desktop app: file explorer, backlinks panel (real vault index; it was never filled), Quick Switcher (`Mod+O`), autosave after 2 s and on exit, `--vault`; opening a note saves the previous one and never drops an unsaved new note |
| 2026-10-20 | G4.6: Appearance (scheme, default view, theme, snippets) saved in `<vault>/.pyrite/` and restored by `vault.open`, best effort under confined access |
| 2026-10-20 | G4.5: GFM tables: detection with alignments (`crates/render/table.rs`), rows rendered as aligned cells in Live Preview and Reading (source while the selection touches the table), `th`/`td`/`tr.head` themable, `document.render` lists tables |
| 2026-10-20 | G4.4: Click a checkbox to toggle it (only its mark changes), click a rendered link to follow it (resolved in the vault; web links open in the browser), per-block layout cache and painting of visible lines only (idle frame, release: 0.27 ms at 2,000 lines, 6.8 ms at 20,000) |
| 2026-10-20 | G4.3: Rendered editor in the desktop app: Live Preview / Source / Reading from render runs, CSS-themed chrome and palette, bundled Liberation fonts, caret and selection from the layout, mouse selection, Up/Down/Page keys by visual rows, palette fixes (scrolling, parameters), clipboard; BUGS.md items fixed |
| 2026-10-20 | G4.2: CSS-subset themes on a style tree (`crates/style`), Markdown inline rendering into styled runs for Source / Live Preview / Reading (`crates/render`), `appearance.*` commands usable from the CLI and MCP, reading/source view toggles, parity raised to 72.1% |
| 2026-10-20 | G4.1: Lossless Markdown: blocks are verbatim source lines with derived kinds, notes saved byte for byte (CRLF, BOM, frontmatter comments and lists), Enter continues lists |
| 2026-10-18 | M3.2: Navigation, search and refactor commands (`link.extractSelection`, `link.openInSplit`, `search.global`, `file.revealInNavigation`, `file.showInSystemExplorer`, `workspace.commandPalette`), parity raised to 69.1% |
| 2026-10-18 | M3.1: Search and quick switcher commands (`find.find`, `find.replace`, `search.tags`, `nav.quickSwitcher`), parity raised to 60.3% |
| 2026-10-18 | M4.1: Frontmatter properties commands (`props.addProperty`, `props.editProperty`, `props.removeProperty`, `props.addTag`), parity raised to 54.4% |
| 2026-10-18 | M2.5: Link creation commands (`link.insertMarkdownLink`, `link.insertEmbed`), parity raised to 48.5% |
| 2026-10-18 | M2.4: Section folding commands (toggle fold, fold all, unfold all), parity raised to 45.6% |
| 2026-10-18 | M2.2: Block and list formatting commands (blockquote, code block, bullet list, numbered list, task list, toggle task), parity raised to 41.2% |
| 2026-10-18 | M2.1: Inline Markdown formatting commands (bold, italic, strikethrough, highlight, code) wrapping/unwrapping selection with markers, parity raised to 33.8% |
| 2026-10-17 | M1.6: End-to-end vertical slice (vault creation, note editing, wikilink insertion, atomic Markdown save, reload via CLI and behavioral tests) |
| 2026-10-17 | M1.5: LinkGraph, backlink computation, wikilink and backlink commands (`link.insertWikilink`, `link.showBacklinks`, `link.followLink`), parity raised to 27.9% |
| 2026-10-17 | M1.4: Wikilinks parsing, extraction, formatting and resolution engine in `crates/formats` |
| 2026-10-17 | M1.3: Vault and note management commands (`file.rename`, `file.delete`, `vault.open`, `vault.newFolder`, `vault.moveFile`), parity raised to 23.5% |
| 2026-10-17 | M1.2: Markdown formats support in `crates/formats`, safe vault scanning and atomic I/O in `crates/engine/src/io.rs` |
| 2026-10-17 | M1.1: Obsidian domain model in `crates/model` (VaultPath, WikiLink, NoteMeta, VaultItem, BlockKind expanded, proptests) |
| 2026-10-17 | Skeleton from the Forge templates: layered workspace, command registry with undo and rollback, catalog, CLI, control channel, MCP, xtask gates |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-09 | minor | The owner's decision: a new version, the parity percentage restarts from the widened catalog |
| 2026-11-05 | minor | Mermaid: more diagram types |
| 2026-11-04 | minor | Alpha; temporary vaults, settings window |
| 2026-11-03 | minor | i18n step 3: 50 languages |
| 2026-11-03 | minor | i18n step 2: Spanish, Portuguese, German, Italian |
| 2026-11-03 | minor | i18n step 1: French |
| 2026-11-03 | minor | Owner's bugs: tables (grid picker, menu, `+`, Backspace in a cell) |
| 2026-10-23 | minor | Owner's bugs: title bar, ribbon, CLI listing |
| 2026-10-22 | minor | Math, Mermaid, R3, search, navigation, bookmarks, panes, PDF pictures; numbers |
| 2026-10-22 | minor | Code highlighting, footnotes; the owner's icon, the system's folder dialog; numbers |
| 2026-10-22 | minor | R1 done (pane tree), callouts, owner's bugs (names, Wayland window, --verbose); numbers re-measured |
| 2026-10-21 | minor | Milestone S, R2, editor menu, state kept on closing, icon; bugs/ folder; numbers re-measured |
| 2026-10-21 | minor | Review: open bugs, planned next (safety, refactoring, rendering), numbers re-measured, code health row |
| 2026-10-21 | minor | Catalog 100%: PDF, split panes, canvas, agent control |
| 2026-10-21 | minor | Search pane, panels, embeds |
| 2026-10-21 | minor | Graph time-lapse; full screen and Focus Mode; headline numbers |
| 2026-10-21 | minor | BUGS.md: graph button, menus with icons, tabs reopened |
| 2026-10-20 | minor | Settings window, formatting bar, toolbar icons |
| 2026-10-20 | minor | Tabs; settings panel and tabs listed under Planned next |
| 2026-10-20 | minor | BUGS.md: editing keys, unresolved links create notes |
| 2026-10-20 | minor | T5: built-in dark themes |
| 2026-10-20 | minor | T1–T4: CSS subset, vocabulary, theme settings |
| 2026-10-20 | minor | All summaries brought up to date: headline numbers (measured and estimated), dimensions, bugs, stage |
| 2026-10-20 | minor | Extensions and Obsidian plugin bridge designed |
| 2026-10-20 | minor | G5.2: note management |
| 2026-10-20 | minor | G5.1: vault shell |
| 2026-10-20 | minor | G4.6: appearance settings |
| 2026-10-20 | minor | G4.5: GFM tables |
| 2026-10-20 | minor | G4.4: editor interactions, layout cache |
| 2026-10-20 | minor | G4.3: rendered editor |
| 2026-10-20 | minor | G4.2: CSS themes, render runs, appearance commands |
| 2026-10-20 | minor | G4.1: lossless Markdown source |
| 2026-10-18 | minor | M3.2: Navigation, search and refactor commands (extractSelection, openInSplit, search.global, revealInNavigation, showInSystemExplorer, workspace.commandPalette) |
| 2026-10-18 | minor | M3.1: Search and quick switcher commands (find, replace, search tags, quick switcher) |
| 2026-10-18 | minor | M4.1: Frontmatter properties commands (addProperty, editProperty, removeProperty, addTag) |
| 2026-10-18 | minor | M2.5: Link creation commands (insert Markdown link, insert embed) |
| 2026-10-18 | minor | M2.4: Section folding commands (toggle fold, fold all, unfold all) |
| 2026-10-18 | minor | M2.2: Block and list formatting commands (blockquote, code block, bullet list, numbered list, task list, toggle task) |
| 2026-10-18 | minor | M2.1: Inline formatting commands (bold, italic, strikethrough, highlight, code) |
| 2026-10-17 | major | First version |
