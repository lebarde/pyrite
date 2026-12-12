# Obsidian's settings, observed: what to take for Pyrite's

> **Last reviewed:** 2026-12-12 · **Last updated:** 2026-12-12 · **Change:** major (first study) · **Target:** Obsidian 1.15.1

The owner asked (2026-12-12) for a long look at Obsidian, its settings first: the big
features Pyrite lacks, how the settings are arranged by category, whether its ergonomics are
worth following, and measurements to set beside Pyrite's. This is the written report, to decide
later whether Pyrite follows Obsidian's way. Nothing here is decided yet: the questions are at
the end.

## Method

Obsidian 1.15.1 (the version installed on the owner's machine) was run black-box, as
[AGENTS.md](../AGENTS.md) § Clean room says: no network (`unshare -rn`), a virtual screen
(`Xvfb`), a home and settings folder of its own, a throwaway vault of synthetic notes, then
Pyrite's own benchmark vault. Only the running app was asked (its window's elements, its
commands), through Electron's debugging port. Screenshots and dumps stay in
`plan/observations/` (ignored by git). The app ran in French; setting names below are given in
our own English words. Pyrite's side is its settings' description (`workspace.openSettings`,
130 settings in 20 sections, 21 with the Assistant's when the window has one).

## How Obsidian arranges its settings

- **A sidebar in two groups, then a third.** *Options*: General, Appearance, Interface,
  Editor, Files and links, Hotkeys, Keychain, Core plugins, Community plugins (9 tabs). Under
  it, *Core plugins*: one tab per enabled core plugin that has settings (10 in a default vault:
  page preview, canvas, note composer, templates, daily notes, command palette, file recovery,
  backlinks, quick switcher, sync). A plugin's tab shows only while the plugin is on. Then
  *Community plugins*, the same for installed ones. Each tab has an icon.
- **Inside a tab, groups in cards.** The settings of a tab sit in rounded boxes, one per group,
  with a bold title between them: the Editor has a first box, then *Display*, *Behaviour*,
  *Advanced*; Files and links has *Links*, *Trash*, *Advanced*; Appearance has *Font*,
  *Advanced*. *Advanced* is always last.
- **One row per setting**: its name, a sentence under it (almost every row has one, some with a
  link to the help), the control at the right: a switch, a drop-down, a slider (with a reset
  arrow), a text field, a colour (with a reset arrow), buttons.
- **Rows that open a page.** A rich setting is one row with a summary and a chevron (CSS
  snippets: "0 on ›"; each of the three fonts ›): a click opens its own page, with a way back.
  The list stays short; the detail is one step away.
- **The core plugins' list** has its own search field, and on each plugin a switch, a gear that
  jumps to its settings tab, and a second icon (not tried).
- **The search field** at the top of the sidebar replaces the tabs with what it finds, grouped
  under each tab's name, the word found in bold; a page (a font) is a result of its own.
- **The settings open in a window of their own** (an Interface setting, on by default here).
- **Hotkeys**: a filter field, chips (all, assigned, assigned by me, unassigned), a key icon
  that filters by a key pressed, each command with its key (or "none") and a + to add one.
  Pyrite already does the same (#35, M31).
- **Counts.** About 110 settings in the 9 option tabs and the plugin tabs, besides the hotkeys
  and the plugin switches (29 core plugins).

## Pyrite beside it

Pyrite's settings are one flat list of 21 sections: General, Editor, Spell check, Full screen,
Files and links, Templates, Daily notes, Unique note creator, Quick switcher, Canvas, Page
preview, Note composer, File recovery, Graph, Appearance, Assistant, Toolbars, Command palette,
Core plugins, CSS snippets, Hotkeys. App options and a plugin's settings are side by side; a
section has no groups inside (the Editor's 19 rows in one run, Files and links' 17). Each row has
its name, its sentence and its control, as Obsidian's. Every setting is a command, so the
palette, the CLI and agents reach them too; on a phone the sections are pages, one at a time.

| Obsidian's tab | Where Pyrite has it |
|---|---|
| General (language, startup alert, help; updates, account, licence) | General (no updates, account or licence: not a service) |
| Appearance (scheme, accent, themes, snippets, fonts, font size, app icon) | Appearance, CSS snippets (a section of its own) |
| Interface (tab title bar, ribbon, zoom, native menus, window frame, settings window) | Appearance (ribbon, frame), Toolbars |
| Editor (+ Display, Behaviour, Advanced) | Editor, Spell check (a section of its own), Full screen |
| Files and links (+ Links, Trash, Advanced) | Files and links |
| Hotkeys | Hotkeys |
| Keychain | — |
| Core plugins (29 switches) | Core plugins (22 switches) |
| Community plugins | — (by design; see [extensions.md](extensions.md)) |
| A tab per core plugin | Templates, Daily notes, Unique note creator, Quick switcher, Canvas, Page preview, Note composer, File recovery, Command palette: sections among the others |
| — | Graph, Assistant, Toolbars, Full screen, Spell check |

## What Pyrite lacks

The big ones first; small ones after. Services (sync, publish, account) are left out, as in
[obsidian-inventory.md](obsidian-inventory.md).

- **Keychain** (a tab of its own since 1.11): secrets kept by the app for plugins to use. Pyrite
  keeps an assistant connector's key with the connector, written apart (`chat::KEYS`), and has
  no plugins; a keychain would matter if other features need keys (a web clipper, a sync).
- **Web viewer** (a core plugin): links to web pages open in a tab of the app. Absent.
- **Slash commands** (a core plugin): `/` in the editor opens the commands at the caret. Pyrite
  has `/` in the chat's field (2026-12-12), not in a note.
- **The core features as plugins that can be turned off**: search, file explorer, command
  palette, quick switcher, outline, word count are switches in Obsidian; in Pyrite some are not
  (always on). Small, and maybe not wanted.
- **Interface**: a zoom level for the whole window as a setting (Pyrite zooms the window by its
  commands, `app.zoomIn` and Mod+=, but has no row for it), showing or hiding the tabs' title
  bar, native menus, the settings in their own window, hardware acceleration. The last three
  come from Electron; only the zoom's row and the title bar matter.
- **Editor**: folding by indentation (Pyrite folds lists). (The editing mode in the status bar,
  a menu that switches it, Pyrite has.)
- **Canvas**: what Ctrl and a drag do, whether a card shows its label, the zoom under which cards
  hide their content (3 settings Pyrite lacks).
- **Page preview**: Obsidian asks for Ctrl in 10 places (the tab header, the properties view, the
  outline and bases among them); Pyrite in 7.
- **General**: an on/off for the command-line interface (Pyrite's CLI is a separate program,
  always there).

What Pyrite has that Obsidian's settings don't: spell check's dictionaries as a page, Focus
Mode, the toolbars (ribbon, quick access, mobile toolbar, quick action), the assistant, a
translucent window, pictures from the internet (blocked or not), the local graph's depth, a
keymap choice (Obsidian: a Vim switch).

## Ergonomics: worth taking?

In order of what it would bring:

1. **Groups inside a section** (Display, Behaviour, Advanced, last). The Editor's 19 rows and
   Files and links' 17 would read in three short runs each. Cheap: a heading kind in the
   settings' description (`kind: "heading"`), which the phone pages show as well. Recommended.
2. **Two levels in the sidebar**: the app's options, then the plugins' sections under their own
   title, a plugin's section only while it is on. Pyrite's 21 sections would be about 9 options
   and 12 plugins, and turning a plugin off would take its section away. Recommended, with
   question 1 below.
3. **A row that opens a page** for what is long: CSS snippets, the fonts, the dictionaries, the
   pinned commands, the toolbars' lists. The sections stay short; a phone already shows pages.
4. **The gear in the core plugins' list** that jumps to a plugin's settings, and a search field
   over that list. Small, useful.
5. **A reset arrow** beside a slider or a colour (Pyrite: font size, accent).
6. **Search results grouped under their section** in the sidebar, the word in bold. Pyrite's
   search of the settings (`workspace.searchSettings`) should be set beside it in the window.

Not worth taking: the settings in an OS window of their own (Pyrite is one window, and a
phone has no windows), Electron's switches, the account and update rows.

## Measured beside Pyrite

Same machine, same data (Pyrite's benchmark vault of 20,000 notes, its note of 200,000 lines),
both in a virtual screen with software rendering. Obsidian is timed from inside (its page's
clock, `performance.now`), Pyrite by `cargo xtask bench` and its control channel. The
conditions differ, so read the ratios, not the digits: Obsidian draws through Chromium, and its
graph through WebGL, which software rendering slows far more than Pyrite's.

| What | Obsidian 1.15.1 | Pyrite 0.7.2 |
|---|---|---|
| Launch until the 20,000 notes are indexed (links resolved) | 12 s the first time, 3.4 s after (it keeps a cache) | 0.5 s each time (no cache) |
| Quick Switcher, a keystroke (20,000 notes) | 27 ms (36 at most) | 2.9 ms (the frame) |
| Search with no match (every note read) | 150–200 ms | 26 ms |
| Search for a common word | first results at 450 ms, all 158,000 lines at 0.9–1.2 s | the first 200 notes: 7 ms (it stops at 1,000 notes) |
| Opening the note of 200,000 lines (again) | 168 ms (58 s the first time, a search running) | 75 ms (20 ms to read it, 55 for the first frames) |
| Typing in it, a keystroke | 24 ms of work (39 at most) | 5.6 ms (the whole frame) |
| Enter in it | 29 ms | 5.4 ms |
| Scrolling it | 60 frames a second, one stall of 282 ms | 0.6 ms a frame |
| Graph of 20,000 notes | 21 frames a second (WebGL in software: not comparable) | 14.8 ms a frame (without the GPU) |
| Memory, the vault and the huge note open | about 4 GB (7 processes, proportional set size; a big search and the graph had been open) | 370 MB |

## Questions for the owner

1. Arrange the settings as Obsidian does: the app's options, then the plugins' sections apart,
   a plugin's shown only while it is on?
2. Groups inside the long sections (Display, Behaviour, Advanced last)?
3. Pages for the long settings (snippets, fonts, dictionaries, toolbars)?
4. Which missing features to plan: the web viewer, `/` in the editor, the window's zoom as a
   setting, the three canvas settings, a keychain?
