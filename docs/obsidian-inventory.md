# What Obsidian has and Pyrite doesn't

> **Last reviewed:** 2026-11-09 · **Last updated:** 2026-11-09 · **Change:** patch (two rows from memory, not three) · **Target:** Obsidian 1.8.10

The inventory behind the widened catalog: every feature of Obsidian found missing from Pyrite on 2026-11-09, what Pyrite does instead, and where the work is tracked. The ids are the ones in `crates/engine/src/catalog.rs`; the coverage is [`parity-checklist.md`](parity-checklist.md); the ranked work is gaps #24 to #32 of [`gaps.md`](gaps.md).

## Method and its limits

- **Obsidian's side:** its public documentation and changelog, read on 2026-11-09 (help pages for the core plugins, links, embeds, file formats, URIs, settings and hotkeys; the changelog from 1.15.1 back to 1.8.2). Feature names only, in our own words (AGENTS.md § Clean room). No Obsidian window was observed for this inventory.
- **Pyrite's side:** the 290 commands of the registry, the settings' code, and a search of the sources for each feature. "Absent" means no command and no code doing it; where a neighbouring feature exists, the row says so.
- **Which version:** the changelog dates what came after 1.8.10. A feature it doesn't date is taken to exist at 1.8.10, as the help describes today's Obsidian. Two rows rest on memory and are marked *(to observe)*.
- **Two lists.** `CATALOG` holds Obsidian 1.8.10's features and counts in the coverage. `LATER` holds what came after 1.8.10, or what is a service rather than a feature of the app: it is listed apart and doesn't count, because the target is 1.8.10. Bases are in `LATER`.
- **A row is a unit of work, not a promise of equal size.** Vim bindings and a date insertion are one row each. Sizes: S (hours), M (a day or two), L (several days), XL (weeks); all estimated.

## Summary

| Theme | Rows in `CATALOG` | Rows in `LATER` | Gap |
|---|---|---|---|
| Bases | 0 | 31 | #24 |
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

Bases came with Obsidian 1.9.0 (May 2025): a `.base` file, in YAML, describes a table of the vault's notes, filtered and computed from their properties, and editing a cell edits the note's frontmatter. Pyrite has none of it. It has what Bases stand on: typed properties (`props.*`), the vault index, a query language (`engine::query`), code fences rendered in a note.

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
| Indent, unindent a list item | Tab and Shift+Tab | **Tab does nothing outside a table**; nesting has to be typed | `edit.indent`, `edit.unindent` | S |
| Delete the line | `Mod+Shift+K` | absent | `edit.deleteLine` | S |
| Paste without formatting | `Mod+Shift+V` | absent | `edit.pastePlain` | S |
| Pasted HTML becomes Markdown | setting, on by default | absent | `editor.setConvertHtml` | M |
| Auto-pair brackets, Markdown | typing `(` or `**` closes it | absent | `editor.setAutoPairBrackets`, `editor.setAutoPairMarkdown` | S |
| Smart lists | continue, renumber, leave a list | Enter continues a list; no setting, no renumbering seen | `editor.setSmartLists` | M |
| Indent with tabs, visual width | settings | absent | `editor.setIndentTabs`, `editor.setIndentWidth` | S |
| Vim key bindings | a mode of the editor | absent | `editor.setVim` | XL |
| Focus new tabs | setting | absent | `editor.setFocusNewTabs` | S |
| Insert footnote | at the caret, numbered (1.8.2) | rendered only | `format.insertFootnote` | S |
| Insert callout, math block, rule | commands | Mermaid and tables only (`diagram.insert`, `table.insert`) | `format.insertCallout`, `format.insertMath`, `format.insertRule` | S |
| Toggle comment | `%%` around the selection | `%%` rendered, no command | `format.toggleComment` | S |
| Clear formatting | removes the inline marks | absent | `format.clear` | S |
| Readable line length | setting | absent | `editor.setReadableLength` | S |
| Line numbers, indentation guides | settings | absent | `editor.setLineNumbers`, `editor.setIndentGuides` | S |
| Fold settings | fold by heading, by indent | headings only, no setting; lists don't fold | `editor.setFolding` | M |
| Right-to-left | setting | waits for a shaping engine (AGENTS.md § i18n) | `editor.setRtl` | L |
| After 1.8.10 | highlight colours (1.14), a URL pasted over a selection (1.11), pictures resized by dragging (1.12), copied (1.12.2), viewed full screen (1.13.2) | absent | `LATER` | S to M |

## Links and navigation (gap #27)

| Feature | Obsidian | Pyrite today | Id | Size |
|---|---|---|---|---|
| Back and forward | through the notes visited | **absent** | `nav.back`, `nav.forward` | M |
| Copy a link to a block or heading | from the editor's menu | absent; `Note#^block` is resolved and previewed | `link.copyBlockLink`, `link.copyHeadingLink` | S |
| Block suggestions | `[[Note#^` lists the blocks, creates the id | absent | `link.suggestBlocks` | M |
| Vault-wide headings | `[[##` | absent; `#` in a known note works | `link.suggestVaultHeadings` | M |
| New link format | shortest, relative, absolute | always the shortest | `files.setNewLinkFormat` | M |
| Use Wikilinks | off: Markdown links | always wikilinks when typing | `files.setUseWikilinks` | S |
| Rename a heading *(to observe)* | links to it follow | absent | `link.renameHeading` | M |
| URI scheme | `open`, `new`, `daily`, `search`, callbacks | Pyrite copies `pyrite://open` links; nothing registers or reads them | `uri.open`, `uri.new`, `uri.daily`, `uri.search`, `uri.setCallbacks` | M |
| After 1.8.10 | `unique`, `choose-vault`, append under a heading | absent | `LATER` | S |

## Files (gap #28)

| Feature | Obsidian | Pyrite today | Id | Size |
|---|---|---|---|---|
| Move by dragging | files and folders in the explorer | **absent**; `vault.moveFile` from a menu or the palette | `files.moveDragged` | M |
| Select several | Alt+click, Shift+click | absent | `files.select` | M |
| Expand, collapse all | buttons | absent | `files.expandAll`, `files.collapseAll` | S |
| Auto-reveal | follows the active note | `file.revealInNavigation` on demand | `files.setAutoReveal` | S |
| Open to the right, in the default app | file menu | new tab only (`link.openInSplit` for links) | `file.openToRight`, `file.openInDefaultApp` | S |
| Excluded files | hidden from search, graph and suggestions | absent | `files.setExcluded` | M |
| Deleted files | system trash, `.trash`, permanent | always `.trash` | `files.setDeletedLocation` | S |
| Confirm deletion | setting | always asked | `files.setConfirmDelete` | S |
| Show all file types | setting | absent | `files.setShowAllTypes` | S |
| Override config folder | setting | `.pyrite/` | `files.setConfigFolder` | M |
| Rebuild the cache | button | `vault.refresh` | `vault.rebuildCache` | S |
| After 1.8.10 | default file to open (1.11), attachments deleted with the note (1.12); Markdown links in properties (1.11), a property deleted everywhere (1.10.3) | absent | `LATER` | S |

## Search (gap #29)

The query language is covered (operators, property searches, regex, `query` blocks). Around it:

| Feature | Pyrite today | Id | Size |
|---|---|---|---|
| Sort results (name, modified, created) | one order | `search.setSort` | S |
| Explain the search term | absent | `search.setExplain` | S |
| Collapse results, more context | absent | `search.setCollapsed`, `search.setContext` | S |
| Copy the results | absent | `search.copyResults` | S |
| Search the selected text | absent | `search.selection` | S |
| Recent searches | absent | `search.recent` | S |
| After 1.8.10: by relevance, ignoring accents (1.15.1) | absent | `LATER` | S |

## Canvas (gap #30)

Pyrite has cards, media, links, groups, colours, arrows, several cards selected and undo. Missing: duplicate (`canvas.duplicate`), align (`canvas.align`), distribute and arrange (`canvas.arrange`), a card made a file (`canvas.convertToFile`), a card's file swapped (`canvas.swapFile`), a card narrowed to a heading or block (`canvas.narrowCard`), following a connection (`canvas.followArrow`), a group's background picture (`canvas.setGroupBackground`), snapping (`canvas.setSnap`), read-only (`canvas.setReadOnly`), zoom to selection (`canvas.zoomToSelection`), jump to a group (`canvas.jumpToGroup`), export as PNG (`canvas.exportPng`). Each is S to M. Web pages as cards stay out: egui has no browser engine (gap #12). After 1.8.10: backlinks from canvases (1.12), a base as a card (1.9.5).

## Media (gap #31)

| Feature | Pyrite today | Id | Size |
|---|---|---|---|
| Audio and video in a note | their files are attachments; nothing plays them | `embed.audio`, `embed.video` | L, needs pure-Rust decoders; a dependency decision |
| PDF in a note or a tab (`#page=`, `#height=`) | Pyrite writes PDFs but doesn't show them | `embed.pdf` | XL, no pure-Rust renderer known to be ready |
| A picture in its own tab | shown only embedded | `file.openImage` | S |
| External pictures (`![](https://…)`) | not fetched: only `engine::dictionaries` goes on the network | `embed.externalImage` | M, owner's decision |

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
| Mobile apps | the owner's open idea (`bugs/Plus tard_Application Android - IOS.md`) |

## What Pyrite has beyond Obsidian

So that the list above isn't read as the whole picture: every command from the command line, the control channel and MCP; a graph time-lapse; replace across the vault; macros; Mermaid drawn without a browser; shortcut hints in the status bar; 50 interface languages.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-09 | patch | Two rows rest on memory, not three |
| 2026-11-09 | major | First version: the inventory behind the widened catalog |
