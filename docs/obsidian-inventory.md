# What Obsidian has and Pyrite doesn't

> **Last reviewed:** 2026-11-09 · **Last updated:** 2026-11-12 · **Change:** minor (mobile apps: Android started) · **Target:** Obsidian 1.8.10

The inventory behind the widened catalog: every feature of Obsidian found missing from Pyrite on 2026-11-09, what Pyrite does instead, and where the work is tracked. The ids are the ones in `crates/engine/src/catalog.rs`; the coverage is [`parity-checklist.md`](parity-checklist.md); the ranked work is gaps #24 to #32 of [`gaps.md`](gaps.md).

## Method and its limits

- **Obsidian's side:** its public documentation and changelog, read on 2026-11-09 (help pages for the core plugins, links, embeds, file formats, URIs, settings and hotkeys; the changelog from 1.15.1 back to 1.8.2). Feature names only, in our own words (AGENTS.md § Clean room). No Obsidian window was observed for this inventory.
- **Pyrite's side:** the 290 commands of the registry, the settings' code, and a search of the sources for each feature. "Absent" means no command and no code doing it; where a neighbouring feature exists, the row says so.
- **Which version:** the changelog dates what came after 1.8.10. A feature it doesn't date is taken to exist at 1.8.10, as the help describes today's Obsidian. Two rows rest on memory and are marked *(to observe)*.
- **Two lists.** `CATALOG` holds Obsidian 1.8.10's features and counts in the coverage. `LATER` holds what came after 1.8.10, or what is a service rather than a feature of the app: it is listed apart and doesn't count, because the target is 1.8.10. Bases came after 1.8.10; at the owner's request they were built and moved to `CATALOG` on 2026-11-10, but for the map view.
- **A row is a unit of work, not a promise of equal size.** Vim bindings and a date insertion are one row each. Sizes: S (hours), M (a day or two), L (several days), XL (weeks); all estimated.

## Summary

| Theme | Rows in `CATALOG` | Rows in `LATER` | Gap |
|---|---|---|---|
| Bases (done 2026-11-10) | 30 | 1 | #24 |
| Core plugins left (Note Composer, Workspaces, Unique notes, Slides, Audio, Daily notes, Format converter) | 16 | 2 | #25 |
| Editing commands and editor settings | 23 | 5 | #26 |
| Links, navigation, URIs | 14 | 3 | #27 |
| File explorer, file settings, properties | 13 | 4 | #28 |
| Search options | 7 | 2 | #29 |
| Canvas | 13 | 1 | #30 |
| Media (audio, video, PDF, pictures) | 5 | 0 | #31 |
| Window and appearance | 9 | 3 | #26, #28 |
| Services and ecosystem | 0 | 8 | #14, #32 |
| **Total** | **100** | **59** | |

## Bases (after 1.8.10; owner's request, reserved for later)

Bases came with Obsidian 1.9.0 (May 2025): a `.base` file, in YAML, describes a table of the vault's notes, filtered and computed from their properties, and editing a cell edits the note's frontmatter. Done on 2026-11-10 (`engine::bases`, `cmd::bases`, `ui::bases`), from the published documentation: every part of the table below but the map view, which needs map tiles from the network (the owner's decision). The keys the documentation doesn't name (`sort`, `columnSize`, `image`, `cardSize`, `imageFit`, `imageAspectRatio`, `rowHeight`) follow what Obsidian writes, from memory: *(to observe)*.

| Part | What it covers | Since | Size |
|---|---|---|---|
| File and embedding | `.base` files; `![[File.base]]`, `![[File.base#View]]`; a fenced block; a canvas card | 1.9, 1.9.5 | M |
| Expression language | operators on numbers, text, dates and durations; functions on values, dates, text, numbers, lists, links, files, objects and regular expressions | 1.9, stabilized at 1.9.2 | L |
| Properties | `note.x`, `file.*` (name, path, folder, ext, size, ctime, mtime, tags, links, embeds, backlinks, properties), `formula.*`, the `this` object | 1.9 to 1.9.8 | M |
| Filters | `and`, `or`, `not`, global and per view | 1.9 | M |
| Table view | columns, resizing, editing a cell, keyboard navigation, copy and paste, undo | 1.9, 1.10 | L |
| Cards, List, Kanban | a picture property, card size; a list; columns by a property | 1.9.3, 1.10, 1.14 | M each |
| Map view | through an official community plugin | 1.10 | L, needs map tiles (network: owner's decision) |
| Sort, group, summaries, limit | several sorts; one group per view with an order and collapse; average, min, max, sum, range, median, standard deviation, earliest, latest, checked, unchecked, empty, filled, unique | 1.9.3, 1.10, 1.14 | M |
| Toolbar | views, results, sort, group, filter, properties, search, new | 1.9 to 1.14 | M |
| Results out | CSV, clipboard; for agents, a command answering the rows as JSON | 1.9.4 | S |

**Design notes for later.** The format changed in incompatible ways up to 1.9.2 (function names, then the formula syntax), so Pyrite should read the format as it stands now. The expression language belongs in the engine, below the UI, with bounded evaluation (formulas may refer to each other: cycles are refused; a limit on time and depth, as in AGENTS.md § Never crash). A base must never rewrite a note beyond the property edited. The published `.base` documentation is the source; nothing is read from Obsidian's installation.

## Core plugins left (gap #25)

| Feature | Obsidian | Pyrite today | Id | Size |
|---|---|---|---|---|
| Note Composer: merge | merge a note into another, at its start or end | absent | `file.merge` | M |
| Note Composer: options | what the extracted text leaves (a link, an embed, nothing), a template | `link.extractSelection` extracts, no options | `composer.setOptions` | S |
| Workspaces | save, load and delete window layouts | one layout, restored with the vault (`workspace.restoreTabs`) | `workspaces.save`, `.load`, `.delete` | M |
| Unique note creator | a note named by a timestamp, in a folder, from a template | absent | `tools.newUniqueNote`, `tools.setUniqueNote` | S |
| Slides | a note cut at `---`, shown full window | absent | `slides.start` | M |
| Audio recorder | records into the vault, embeds it in the note | absent; needs a pure-Rust capture path | `audio.toggleRecording` | L |
| Daily notes: settings | folder, name format, template, date folders | `YYYY-MM-DD.md` at the vault's root, no template | `tools.setDailyNote` | S |
| Daily notes: neighbours *(to observe)* | previous and next daily note | absent | `tools.previousDailyNote`, `tools.nextDailyNote` | S |
| Templates: insert date, time | at the caret | `{{date}}`, `{{time}}` in a template only | `tools.insertDate`, `tools.insertTime` | S |
| Format converter | older syntaxes rewritten across the vault | absent | `tools.convertFormats` | M |
| Core plugin switches | each one on or off | always on | `plugins.setCorePlugin` | M |
| Footnotes view | list of the note's footnotes (1.9) | footnotes rendered, no view | `workspace.showFootnotes` (`LATER`) | S |

## Editing (gap #26)

| Feature | Obsidian | Pyrite today | Id | Size |
|---|---|---|---|---|
| Vim key bindings | a mode of the editor | done (2026-11-10): every mode, motions, operators, text objects, registers, search, the command line, marks, jumps, macros ([keymaps.md](keymaps.md)); left: search highlighting, a `.vimrc` | `editor.setKeymap`, `keys.press` | S left |
| Right-to-left | setting | waits for a shaping engine (AGENTS.md § i18n) | `editor.setRtl` | L |
| After 1.8.10 | highlight colours (1.14), a URL pasted over a selection (1.11), pictures resized by dragging (1.12), copied (1.12.2), viewed full screen (1.13.2) | absent | `LATER` | S to M |

## Links and navigation (gap #27)

| Feature | Obsidian | Pyrite today | Id | Size |
|---|---|---|---|---|
| URI scheme, the rest | `overwrite`, `append`; a running window takes the link; Windows and macOS register the scheme | handled: `open`, `new`, `daily`, `search`, callbacks (Linux entry; a new window per link) | `uri.*` | M |
| After 1.8.10 | `unique`, `choose-vault`, append under a heading | absent | `LATER` | S |

## Files (gap #28)

Closed on 2026-11-10: dragging rows onto a folder (`files.moveDragged`), Alt+click and Shift+click (`files.select`), Expand and Collapse All, Auto-reveal, Open to the Right, Open in Default App, excluded files, deleted files (the system's trash on Linux and macOS, the vault's `.trash`, or for good), confirming deletion, the file types listed, this device's settings folder, Rebuild Vault Cache ([gaps.md](gaps.md#closed)). Left:

| Feature | Obsidian | Pyrite today | Id | Size |
|---|---|---|---|---|
| Windows' Recycle Bin | Deleted files › system trash | refused on Windows (the system's API isn't bound) | `files.setDeletedLocation` | S |
| After 1.8.10 | default file to open (1.11), attachments deleted with the note (1.12); Markdown links in properties (1.11), a property deleted everywhere (1.10.3) | absent | `LATER` | S |

## Search (gap #29)

Done on 2026-11-11; the options are kept with the vault's (`options.json`), as Obsidian keeps them with its workspace. To observe in Obsidian 1.8.10: the copy dialog's choices and the number of recent searches kept (Pyrite: ten).

The query language is covered (operators, property searches, regex, `query` blocks). Around it:

| Feature | Pyrite today | Id | Size |
|---|---|---|---|
| Sort results (name, modified, created) | done (2026-11-11): by name A to Z (the default, as Obsidian's), Z to A, modified or created time new to old or old to new, from the pane's sort button | `search.setSort` | done |
| Explain the search term | done (2026-11-11): the query in words over the results, each group and term on its line, indented by depth (`search.global` answers the tree as `explain`) | `search.setExplain` | done |
| Collapse results, more context | done (2026-11-11): only the notes found; or each line with the nearest written line before and after it, and longer | `search.setCollapsed`, `search.setContext` | done |
| Copy the results | done (2026-11-11): the notes found, in the pane's order, as links (written as new links are), paths or names, with their lines if asked | `search.copyResults` | done |
| Search the selected text | done (2026-11-11): the selection as an exact phrase (Mod+Shift+F also takes the selection, as before) | `search.selection` | done |
| Recent searches | done (2026-11-11): the last ten, most recent first, kept when Enter is pressed or a result opened; offered while the field is empty; cleared from their header | `search.recent` | done |
| After 1.8.10: by relevance, ignoring accents (1.15.1) | absent | `LATER` | S |

## Canvas (gap #30)

Done on 2026-11-10: duplicate (`canvas.duplicate`), align (`canvas.align`), distribute and arrange (`canvas.arrange`), a card made a file (`canvas.convertToFile`), a card's file swapped (`canvas.swapFile`), a card narrowed to a heading or block (`canvas.narrowCard`), following a connection (`canvas.followArrow`), a group's background picture (`canvas.setGroupBackground`), snapping (`canvas.setSnap`), read-only (`canvas.setReadOnly`), zoom to selection (`canvas.zoomToSelection`), jump to a group (`canvas.jumpToGroup`), export as PNG (`canvas.exportPng`). Each follows Obsidian's documentation and memory of it; the menus' wording and the keys (Mod+D, Shift+1, Shift+2) wait to be confirmed by observation. Web pages as cards stay out: egui has no browser engine (gap #12). After 1.8.10: backlinks from canvases (1.12), a base as a card (1.9.5).

## Media (gap #31)

| Feature | Pyrite today | Id | Size |
|---|---|---|---|
| Audio and video in a note | a tab and an embed say what the file is and open it in the system's program; nothing plays them: the system's sound output needs the C ALSA library on Linux (`cpal`'s backend), and no pure-Rust H.264 or VP9 decoder is ready | `embed.audio`, `embed.video` | L, the owner's decision (a system library linked) |
| PDF in a note or a tab (`#page=`, `#height=`) | done (2026-11-10): drawn by `hayro` (pure Rust, MIT/Apache-2.0), pages one under the other, the bar's page field, zoom, rotation, find with the places highlighted; `![[x.pdf#page=3&height=400]]` shows the page in a note (the height in points at a 700-point width) | `media.goToPage`, `media.find`, `media.rotate` | done |
| A PDF's text | a page's text copied (`media.copyText`), every page's for agents (`media.pdfText`); not selected by dragging | `media.copyText` | S for the selection |
| A PDF's thumbnails and outline (pdf.js's sidebar) | done (2026-11-11): the right sidebar's Outline view (the bar's first button; the owner's choice, 2026-11-12: as a note's headings) lists the outline, each entry indented by its depth and leading to its page (an explicit destination, a `GoTo` action or a named one), then a thumbnail of each page, the current one framed; `media.showOutline` answers the outline for agents | `media.showOutline` | done |
| A PDF protected by a password | done (2026-11-11): the tab asks for the password (`media.unlock`), kept in memory while the tab is open, never saved nor shown | `media.unlock` | done |
| A picture in its own tab | done (2026-11-10): as big as fits (never bigger than its size), zoomed (the bar, + − 0 1, Mod and the wheel), turned (R), dragged around | `media.open` | done |
| External pictures (`![](https://…)`) | not fetched: only `engine::dictionaries` goes on the network | `embed.externalImage` | M, owner's decision |

To observe in Obsidian 1.8.10: whether `#height=` counts screen pixels of the embed's frame (Pyrite takes points at a 700-point page width), and the PDF viewer's keys (Pyrite: Page Up and Down, the arrows, J K N P, Home, End, F3).

## Window and appearance

Windows of their own (`workspace.openInWindow`, L, already "left out" in gap #9); application zoom (`app.zoomIn`, `app.zoomOut`, `app.zoomReset`, S); the ribbon configured (`appearance.setRibbon`, S); window frame style, translucent window, custom icon (`appearance.setFrame`, `appearance.setTranslucent`, `appearance.setAppIcon`, S to M); several keys for a command (`hotkeys.add`, S). After 1.8.10: a search in the settings (1.13), font size commands (1.14), a search in the bookmarks (1.13).

## Services and ecosystem (gaps #14, #32)

Listed in `LATER`, because each is a decision of the owner (AGENTS.md § Decisions) before it is work:

| Item | Why it waits |
|---|---|
| Sync, Publish | hosted services; Pyrite adds no network service without the owner |
| Web viewer | needs a browser engine; none in egui |
| Community plugins, themes | the plugin bridge (gap #14); a directory means the network |
| Importer, Web Clipper | separate products around the app |
| Mobile apps | decided by the owner (2026-11-12): Android started, without Gradle ([android.md](android.md)); iOS after, on a Mac |

## What Pyrite has beyond Obsidian

So that the list above isn't read as the whole picture: every command from the command line, the control channel and MCP; a graph time-lapse; replace across the vault; macros; Mermaid drawn without a browser; shortcut hints in the status bar; 50 interface languages.
