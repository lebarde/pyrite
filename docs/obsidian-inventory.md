# What Obsidian has and Pyrite doesn't

> **Last reviewed:** 2026-11-20 · **Last updated:** 2026-12-14 · **Change:** minor (a running window takes pyrite:// links; a PDF's text chosen by dragging; two rows done since 2026-11-22 marked so) · **Target:** Obsidian 1.15.1

The inventory behind the widened catalog: every feature of Obsidian found missing from Pyrite on 2026-11-09, then on 2026-11-20 when the target moved to 1.15.1 (§ [Observed in Obsidian 1.15.1](#observed-in-obsidian-1151-gap-33)), what Pyrite does instead, and where the work is tracked. The ids are the ones in `crates/engine/src/catalog.rs`; the coverage is [`parity-checklist.md`](parity-checklist.md); the ranked work is gaps #24 to #32 of [`gaps.md`](gaps.md).

## Method and its limits

- **Obsidian's side:** its public documentation and changelog, read on 2026-11-09 (help pages for the core plugins, links, embeds, file formats, URIs, settings and hotkeys; the changelog from 1.15.1 back to 1.8.2). Feature names only, in our own words (AGENTS.md § Clean room). No Obsidian window was observed for this inventory.
- **Pyrite's side:** the 290 commands of the registry, the settings' code, and a search of the sources for each feature. "Absent" means no command and no code doing it; where a neighbouring feature exists, the row says so.
- **Which version:** the changelog dates what came after 1.8.10. A feature it doesn't date is taken to exist at 1.8.10, as the help describes today's Obsidian. Two rows rest on memory and are marked *(to observe)*.
- **Two lists.** `CATALOG` holds the target's features and counts in the coverage (the target was 1.8.10 until 2026-11-20). `LATER` holds what came after the target, or what is a service rather than a feature of the app: it is listed apart and doesn't count. Bases came after 1.8.10; at the owner's request they were built and moved to `CATALOG` on 2026-11-10, but for the map view, which joined them with the move to 1.15.1.
- **The target moved (owner's decision, 2026-11-20):** from 1.8.10 to 1.15.1, the version installed on the owner's machine, with the lower percentage that comes with it. Every row of `LATER` but the services moved to `CATALOG`; `LATER` keeps the services, and will keep what Obsidian gains after 1.15.1.
- **Observing Obsidian (since 2026-11-20).** Obsidian runs black-box (AGENTS.md § Clean room): with no network (`unshare -rn`, its own empty network namespace), in a virtual screen (`Xvfb`), with a home and settings folder of its own holding a throwaway vault of synthetic notes, and Electron's debugging port, reached through a Unix socket since the namespace has no network to the outside. Through that port, only the running app is asked: its commands and their default keys (the list its palette shows), what a command does to a note, its window's screenshots. Nothing of its installation is read. The results and the scripts stay in `plan/observations/` (ignored by git). Pyrite's keys stay Pyrite's (owner's decision, 2026-11-20): where Obsidian's differ, Pyrite keeps its own, and a new command gets keys in line with Pyrite's; a setting that takes Obsidian's keys may come later.
- **The settings, observed (2026-12-12):** how Obsidian arranges them, what Pyrite's lack, and
  measurements beside Pyrite's, in [obsidian-settings-study.md](obsidian-settings-study.md).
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

The table is as of 2026-11-09. On 2026-11-20 the 21 rows of `LATER` that were features moved to `CATALOG`, and 26 rows came from observing 1.15.1 (below): 290 rows, 214 with a command (73.8 %).

## Observed in Obsidian 1.15.1 (gap #33)

On 2026-11-20 Obsidian 1.15.1 listed 227 commands with every core plugin on. Each was matched with Pyrite's registry (the label, then by hand). Most have their command in Pyrite under another name (a heading level is `format.heading {"level": n}`, the eight tabs `workspace.goToTab`, a table column's alignment `table.alignColumn`, Close This Tab Group `workspace.unsplit`); those without one became rows of `CATALOG`, with those of `LATER`:

| Feature | Pyrite today | Id | Size |
|---|---|---|---|
| Inline math (`$…$`) toggled on the selection | done (2026-11-20, `Mod+Shift+M`) | `format.inlineMath` | done |
| A list item cycled: line, list item, to-do, done | done (2026-11-20, `Mod+Shift+0`) | `format.cycleList` | done |
| Fold more, fold less (one level at a time) | done (2026-11-20) | `format.foldMore`, `format.foldLess` | done |
| Highlight colours (1.14) | done (2026-11-22, observed in 1.14.5): `==🔵words==`, six colours, the emoji hidden with the `==`; wraps, recolours, or takes the highlight off as Obsidian does | `format.highlightColor` | done |
| A URL pasted over a selection makes a link (1.11) | done (2026-11-20): `Mod+V` over text on one line, `[text](https://…)` | `edit.paste` | done |
| A table's row or column duplicated | done (2026-11-20) | `table.duplicateRow`, `table.duplicateColumn` | done |
| The context menu opened at the caret, from the keyboard | done (2026-11-21): the right click's menu under the caret; no key yet (Shift+F10 to propose to the owner) | `editor.contextMenu` | done |
| The properties folded | done (2026-11-20): their heading folds them, per tab | `props.toggleFold` | done |
| An alias added | done (2026-11-20) | `props.addAlias` | done |
| The properties cleared | done (2026-11-20) | `props.clear` | done |
| Markdown links in properties (1.11), a property deleted everywhere (1.10.3) | done: deleted everywhere (a right click on its ×); Markdown links (2026-11-22: indexed and renamed with the note already, now opened from the properties too, listed by `props.markdownLinks`) | `props.markdownLinks`, `props.deleteEverywhere` | M, S |
| A heading's section extracted to a note | done (the heading at or above the caret; a name taken gets a number) | `file.extractHeading` | S |
| A file opened from outside the vault | done (2026-11-22): in a tab of its own, through the system's file dialog; saved where it is, out of the vault's index | `file.openOutside` | done |
| The vault's trash shown | done (2026-11-21): the folder deleted files go to, in the system's file manager (the vault's `.trash` or the system's trash) | `files.showTrash` | done |
| A sandbox vault to try things | done (2026-11-22): Pyrite's own sample notes (English) in the user's cache folder, opened as a temporary vault; a missing note written again, all of them with `reset`, the user's own files kept | `vault.openSandbox` | done |
| Default file to open (1.11), attachments deleted with the note (1.12) | done (2026-11-21): attachments by a setting (2026-11-22: Ask every time, the default, Always or Never, as Obsidian 1.15.1; a file another note names stays); Default file to open is a choice (2026-11-22: Last opened files, New note, Specific file, Today's daily note), opened after the tabs that come back | `files.setDefaultFile`, `files.setDeleteAttachments` | — |
| Backlinks at the foot of the note | done (2026-11-22): a setting (Settings › Editor) lists the notes linking to it under its text | `link.setBacklinksInDocument` | M |
| `unique`, `choose-vault`, append under a heading (URI) | `unique`, `choose-vault` done (2026-11-21); appending under a heading declined by the owner (2026-11-21): a `pyrite://` link never changes a note, any web page can open one (`LATER`, `declined`) | `uri.unique`, `uri.chooseVault`, `uri.appendHeading` | — |
| A heading, a block, all tabs bookmarked; the bookmarks searched (1.13) | done (2026-11-20, the search 2026-11-21: the ones that open, after their groups' titles) | `bookmark.addHeading`, `bookmark.addBlock`, `bookmark.addTabs`, `bookmark.search` | — |
| Backlinks from canvases (1.12) | done (2026-11-22): a note card showing the note, a text card linking to it; listed after the notes in the backlinks panel (a row per board, no card's text) | `canvas.backlinks` | done |
| Search by relevance, ignoring accents (1.15.1) | done (2026-11-20, 2026-11-21) | `search.setSort` (`relevance`), `search.setIgnoreAccents` | done |
| Pictures resized by dragging (1.12), copied (1.12.2), full screen (1.13.2) | done (2026-11-22): copied (a right click on a picture), full screen (a click in Reading view, the arrows between a note's pictures), resized by its corner while editing (the width written in the embed; the height follows, a `WxH` size becomes a width) | `embed.resizeImage`, `embed.copyImage`, `embed.lightbox` | done |
| Footnotes view (1.9) | done (2026-11-21): in the right panel, numbered as Reading view numbers them, a click goes to one | `workspace.showFootnotes` | done |
| Focus the tab group left, right, above or below | done (2026-11-20) | `workspace.focusGroup` | done |
| A tab moved to a new window | done (2026-11-22): `workspace.moveToWindow`, `workspace.openInWindow`, an egui viewport for each | `workspace.moveToWindow` | done |
| The window kept on top | done | `window.toggleAlwaysOnTop` | S |
| Default mode for new tabs (editing or reading) | done (2026-11-22): each tab keeps its view; a split's other pane is painted in the active tab's view until it is focused | `editor.setDefaultMode` | done |
| A search in the settings (1.13), font size commands (1.14) | done (font size 2026-11-20; the settings' search 2026-11-21: every section's settings that match, translated, case and accents aside) | `workspace.searchSettings`, `appearance.stepFontSize` | — |
| Release notes, debug information, reload | done (2026-11-21): debug information copied as text, no note named; release notes from the changelog (in English, as Obsidian's); reload reads the vault, its settings and open notes again, the tabs kept | `app.releaseNotes`, `app.debugInfo`, `app.reload` | done |
| A unique note's link inserted | done (2026-11-20) | `tools.insertUniqueLink` | done |
| Daily note format picker (1.11) | done (2026-11-21): common formats, each with the name it gives today; one's own offered first | `tools.pickDailyFormat` | done |
| Map view of a base (1.10) | done 2026-11-22, offline: the bundled Natural Earth map (countries, borders, towns), the notes' `coordinates` as pins; detailed tiles from a server, with consent, later | `bases.viewMap` | owner's decision of 2026-11-22 ([below](#owners-decisions-of-2026-11-22-media-and-the-network)) |

Left out: Sync, Publish, the web viewer (services, `LATER`), Download Attachments (the network: `LATER`), the mobile Quick Action (mobile only). Settings were not observed yet, only commands: the next step of this gap.

Observed on the way (2026-11-20), beyond the commands: a style toggled at a caret wraps the word there, or takes the markers off inside formatted text, instead of writing empty markers ([behavior-parity.md](behavior-parity.md)); Pyrite now does it.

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
| Map view | through an official community plugin | 1.10 | done 2026-11-22: a bundled world map, offline; tiles with consent later (owner's decision) |
| Sort, group, summaries, limit | several sorts; one group per view with an order and collapse; average, min, max, sum, range, median, standard deviation, earliest, latest, checked, unchecked, empty, filled, unique | 1.9.3, 1.10, 1.14 | M |
| Toolbar | views, results, sort, group, filter, properties, search, new | 1.9 to 1.14 | M |
| Results out | CSV, clipboard; for agents, a command answering the rows as JSON | 1.9.4 | S |

**Design notes for later.** The format changed in incompatible ways up to 1.9.2 (function names, then the formula syntax), so Pyrite should read the format as it stands now. The expression language belongs in the engine, below the UI, with bounded evaluation (formulas may refer to each other: cycles are refused; a limit on time and depth, as in AGENTS.md § Never crash). A base must never rewrite a note beyond the property edited. The published `.base` documentation is the source; nothing is read from Obsidian's installation.

## Core plugins left (gap #25)

| Feature | Obsidian | Pyrite today | Id | Size |
|---|---|---|---|---|
| Note Composer: merge | merge a note into another, at its start or end | done (2026-11-21): the open note's text and the properties the other lacks go into it, the links follow, the note is deleted as Delete File does | `file.merge` | done |
| Note Composer: options | what the extracted text leaves (a link, an embed, nothing), a template | done (2026-11-21) but the template: what an extraction leaves, where a merge goes (Settings › Note composer) | `composer.setOptions` | done |
| Workspaces | save, load and delete window layouts | done (2026-11-21): the tabs, their panes and the side panels under a name (`workspaces.json`) | `workspaces.save`, `.load`, `.delete` | done |
| Unique note creator | a note named by a timestamp, in a folder, from a template | done (2026-11-20; and a link to a new one at the caret, `tools.insertUniqueLink`) | `tools.newUniqueNote`, `tools.setUniqueNote` | done |
| Slides | a note cut at `---`, shown full window | done (2026-11-22): over the whole window, the page enlarged to fill it (its text a little soft: egui scales the drawn page), the arrows, Space, Home, End and Escape, buttons at the foot | `slides.start` | done |
| Audio recorder | records into the vault, embeds it in the note | done (2026-11-22): the microphone through `cpal` (as playback), into the attachments folder as `Recording 20261122153100.wav`, 16-bit mono WAV written as it is heard (Obsidian writes WebM: no pure-Rust Opus encoder is ready); embedded at the caret of the open note when stopped, else opened; the status bar shows the time while it records, a click stops it | `audio.toggleRecording` | done |
| Daily notes: settings | folder, name format, template, date folders | done (2026-11-20) | `tools.setDailyNote` | done |
| Daily notes: neighbours *(to observe)* | previous and next daily note | done (2026-11-20): the nearest that exists | `tools.previousDailyNote`, `tools.nextDailyNote` | done |
| Templates: insert date, time | at the caret | done (2026-11-20) | `tools.insertDate`, `tools.insertTime` | done |
| Format converter | older syntaxes rewritten across the vault | done (2026-11-22): Roam's highlights, to-dos and `#[[tags]]`, Bear's highlights, code left alone | `tools.convertFormats` | M |
| Core plugin switches | each one on or off | done (2026-11-22): 21 of them; off, their commands and settings go, their buttons are off (a panel already open stays until another is chosen) | `plugins.setCorePlugin` | done |
| Footnotes view | list of the note's footnotes (1.9) | done (2026-11-21) | `workspace.showFootnotes` (gap #33) | done |

## Editing (gap #26)

| Feature | Obsidian | Pyrite today | Id | Size |
|---|---|---|---|---|
| Vim key bindings | a mode of the editor | done (2026-11-10): every mode, motions, operators, text objects, registers, search, the command line, marks, jumps, macros ([keymaps.md](keymaps.md)); left: search highlighting, a `.vimrc` | `editor.setKeymap`, `keys.press` | S left |
| Right-to-left | setting | done (2026-11-20): Arabic and Hebrew in their order, a line by its first strong character, else the line before's, its box turned, tables the way of their first cell, the setting turning the properties (observed in 1.15.1); the rest in gap #34 | `editor.setRtl` | M left |
| After 1.8.10 | highlight colours (1.14), a URL pasted over a selection (1.11), pictures resized by dragging (1.12), copied (1.12.2), viewed full screen (1.13.2) | done (2026-11-20 to 22, see gap #33) | gap #33 | done |

## Links and navigation (gap #27)

| Feature | Obsidian | Pyrite today | Id | Size |
|---|---|---|---|---|
| URI scheme, the rest | `overwrite`, `append`; Windows and macOS register the scheme; a running window on Windows takes the link | handled: `open`, `new`, `daily`, `search`, callbacks (Linux entry); a running window takes the link, on Linux and macOS (2026-12-14) | `uri.*` | M |
| After 1.8.10 | `unique`, `choose-vault`, append under a heading | done but appending under a heading | gap #33 | S |

## Files (gap #28)

Closed on 2026-11-10: dragging rows onto a folder (`files.moveDragged`), Alt+click and Shift+click (`files.select`), Expand and Collapse All, Auto-reveal, Open to the Right, Open in Default App, excluded files, deleted files (the system's trash on Linux and macOS, the vault's `.trash`, or for good), confirming deletion, the file types listed, this device's settings folder, Rebuild Vault Cache ([gaps.md](gaps.md#closed)). Left:

| Feature | Obsidian | Pyrite today | Id | Size |
|---|---|---|---|---|
| Windows' Recycle Bin | Deleted files › system trash | refused on Windows (the system's API isn't bound) | `files.setDeletedLocation` | S |
| After 1.8.10 | default file to open (1.11), attachments deleted with the note (1.12); Markdown links in properties (1.11), a property deleted everywhere (1.10.3) | done but Markdown links in properties | gap #33 | S |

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
| After 1.8.10: by relevance, ignoring accents (1.15.1) | done: ignoring accents (2026-11-20, `search.setIgnoreAccents`), by relevance (2026-11-21, `search.setSort`) | gap #33 | done |

## Canvas (gap #30)

Done on 2026-11-10: duplicate (`canvas.duplicate`), align (`canvas.align`), distribute and arrange (`canvas.arrange`), a card made a file (`canvas.convertToFile`), a card's file swapped (`canvas.swapFile`), a card narrowed to a heading or block (`canvas.narrowCard`), following a connection (`canvas.followArrow`), a group's background picture (`canvas.setGroupBackground`), snapping (`canvas.setSnap`), read-only (`canvas.setReadOnly`), zoom to selection (`canvas.zoomToSelection`), jump to a group (`canvas.jumpToGroup`), export as PNG (`canvas.exportPng`). Each follows Obsidian's documentation and memory of it; the menus' wording and the keys (Mod+D, Shift+1, Shift+2) wait to be confirmed by observation. Web pages as cards stay out: egui has no browser engine (gap #12). After 1.8.10: backlinks from canvases (1.12), a base as a card (1.9.5).

## Media (gap #31)

| Feature | Pyrite today | Id | Size |
|---|---|---|---|
| Audio and video in a note | done (2026-11-22): sounds play (`embed.audio`), a bar under the line and in their tab, on the system's output (ALSA's C library on Linux); videos play (`embed.video`) on a 16:9 screen over the same bar, in the note and in their tab, decoded by the system's FFmpeg programs (`ffprobe`, `ffmpeg`, run as processes: pictures as raw RGBA at most 1280 wide and 60 a second, the sound on the same output); one at a time; without FFmpeg, the bar says it is needed | `embed.audio`, `embed.video` | done |
| PDF in a note or a tab (`#page=`, `#height=`) | done (2026-11-10): drawn by `hayro` (pure Rust, MIT/Apache-2.0), pages one under the other, the bar's page field, zoom, rotation, find with the places highlighted; `![[x.pdf#page=3&height=400]]` shows the page in a note (the height in points at a 700-point width) | `media.goToPage`, `media.find`, `media.rotate` | done |
| A PDF's text | a page's text copied (`media.copyText`), every page's for agents (`media.pdfText`); chosen by dragging on a page and copied with Mod+C (2026-12-14) | `media.copyText` | done |
| A PDF's thumbnails and outline (pdf.js's sidebar) | done (2026-11-11): the right sidebar's Outline view (the bar's first button; the owner's choice, 2026-11-12: as a note's headings) lists the outline, each entry indented by its depth and leading to its page (an explicit destination, a `GoTo` action or a named one), then a thumbnail of each page, the current one framed; `media.showOutline` answers the outline for agents | `media.showOutline` | done |
| A PDF protected by a password | done (2026-11-11): the tab asks for the password (`media.unlock`), kept in memory while the tab is open, never saved nor shown | `media.unlock` | done |
| A picture in its own tab | done (2026-11-10): as big as fits (never bigger than its size), zoomed (the bar, + − 0 1, Mod and the wheel), turned (R), dragged around | `media.open` | done |
| External pictures (`![](https://…)`) | done 2026-11-22, with consent: a banner at the top of the note, a setting (Ask first, Always, Never) | `embed.externalImage` | owner's decision of 2026-11-22 ([below](#owners-decisions-of-2026-11-22-media-and-the-network)) |

To observe in Obsidian 1.8.10: whether `#height=` counts screen pixels of the embed's frame (Pyrite takes points at a 700-point page width), and the PDF viewer's keys (Pyrite: Page Up and Down, the arrows, J K N P, Home, End, F3).

## Owner's decisions of 2026-11-22: media and the network

What the owner chose for the five features left (gaps #24, #25, #31); the work starts from here.

- **Sounds played in a note and in their tab** (`embed.audio`): agreed. Decoding by `symphonia` (pure Rust: MP3, FLAC, Ogg Vorbis, WAV, AAC); the sound output by `cpal` (or `rodio` over it), which links the system's C ALSA library on Linux: accepted for this. Done on 2026-11-22 (`rodio` over `cpal`; the i686, armv7 and riscv64 packages are built without it for now, their build machines lacking the library).
- **Videos** (`embed.video`): agreed. No pure-Rust H.264 or VP9 decoder is ready; the way to propose to the owner before starting: FFmpeg from the system's libraries on computers only (Android and the web keep "Open in the default app"), or that link everywhere without playing. The owner agreed later on 2026-11-22 to FFmpeg; done the same day by running the system's FFmpeg programs rather than linking its libraries (nothing to build against or package; `ffmpeg` recommended by the packages), on computers; Android and the web keep "Open in the default app".
- **External pictures** (`embed.externalImage`, `![](https://…)`): fetched only with the user's consent, as mail programs do, since loading a picture tells its server the reader's address and when the note is read. A banner at the top of a note that has some: "This note shows N pictures from the internet. [Show them] [Always for this vault]" (Show them: this note, this session). A setting in Files and links: Remote pictures, Ask (default) / Always / Never. Before loading, each picture keeps its place (a frame with its address, so nothing jumps). Only `http` and `https`, a short timeout, a size limit, no cookies, a cache. The PDF export follows the same choice. Done on 2026-11-22 (`engine::remote`, `ui::remote`; the button says Show them, the setting Ask first).
- **The map view of a base** (`bases.viewMap`): offline by default, a simplified world map bundled with the app (coastlines, borders, large cities, country names: free data such as Natural Earth, a few megabytes), enough to place notes in a country or a region. Detailed tiles from a server (OpenStreetMap or another) only behind the same consent as external pictures (loading a tile tells the server where the reader looks). The offline map done on 2026-11-22 (`ui::map`, `assets/map/world.bin`: Natural Earth 1:50m, 0.5 MB; its keys `coordinates`, `center`, `defaultZoom` written from memory of Obsidian's); the tiles are left for later.
- **The audio recorder** (`audio.toggleRecording`): agreed by the owner later on 2026-11-22, recording to WAV (pure Rust, heavier files) rather than WebM as Obsidian does. Done the same day.

## Window and appearance

Windows of their own (`workspace.openInWindow`, `workspace.moveToWindow`: done, 2026-11-22, an egui viewport for each; closing one brings its tabs back to the main window, and they aren't reopened with the vault); application zoom (`app.zoomIn`, `app.zoomOut`, `app.zoomReset`: done, 2026-11-21); the ribbon shown or hidden and its buttons chosen (`appearance.setRibbon`: done, 2026-11-22, Settings › Appearance and its Ribbon section; the order is set by agents, `items`, not yet by dragging a button); window frame style and a custom icon (`appearance.setFrame`, `appearance.setAppIcon`: done, 2026-11-22, saved with the vault, applied at once), a translucent window (`appearance.setTranslucent`: done, 2026-11-22, from the next start: a window is made see-through when it is created); several keys for a command (`hotkeys.add`: done, 2026-11-21, a `+` in Settings › Hotkeys, four more at most). After 1.8.10: a search in the settings (1.13), font size commands (1.14), a search in the bookmarks (1.13).

## Services and ecosystem (gaps #14, #32)

Listed in `LATER`, because each is a decision of the owner (AGENTS.md § Decisions) before it is work:

| Item | Why it waits |
|---|---|
| Sync, Publish | hosted services; Pyrite adds no network service without the owner |
| Web viewer | needs a browser engine; none in egui |
| Community plugins, themes | the plugin bridge (gap #14); a directory means the network |
| Importer, Web Clipper | separate products around the app |
| Mobile apps | decided by the owner (2026-11-12): Android runs (in the emulator, 2026-11-13), without Gradle; a narrow window shows the side panels as drawers, the Back button closes them then goes back, the formatting bar is the toolbar over the keyboard ([android.md](android.md)); iOS after, on a Mac |

## What Pyrite has beyond Obsidian

So that the list above isn't read as the whole picture: every command from the command line, the control channel and MCP; replace across the vault; macros; Mermaid drawn without a browser; shortcut hints in the status bar; 50 interface languages. (The graph time-lapse once listed here isn't: Obsidian 1.15.1 has one, its graph's *Animate* button, seen on a phone; see [obsidian-mobile.md](obsidian-mobile.md).)
