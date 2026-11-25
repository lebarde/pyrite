# Obsidian on a phone: what Pyrite lacks or does otherwise

> **Last reviewed:** 2026-11-22 · **Last updated:** 2026-11-24 · **Change:** batch 1 of what a desktop can test, under way: M23 to M26 done; M1, M2, M3, M4, M5, M6, M9, M11, M14, M15, M28, M36 and M42 (the owner's request) done (gap #35) · **Target:** Obsidian 1.15.1

Observed on 2026-11-22 as a black box (the screen and its accessibility tree, over adb) on a
Pixel 9 Pro: Obsidian 1.15.1 for Android (version code 404), French interface, in a vault of its
own ("Pyrite observation", app storage, no Sync, every core plugin on but Publish). Labels below
are English glosses of the French ones, not always Obsidian's exact English words.

Size: S (hours), M (a day or two), L (days). Priority: 1 = a mainstream user notices soon.
Status: open unless said.

## Gaps

| # | Item | Obsidian (observed) | Pyrite | Size | Prio |
|---|---|---|---|---|---|
| M1 | Floating navigation bar | A floating pill at the bottom: Back, Forward, quick switcher, new tab, tab switcher (count), ribbon menu (≡). Setting Interface › *Floating navigation* (on; off: a docked bar). Hidden while the keyboard is open | done (2026-11-22): on a narrow window, a pill over the foot of the note with Back, Forward, Quick Switcher, New Tab, the tabs (their number, a list) and ≡ (the ribbon's buttons, then Settings), hidden while the keyboard shows; Settings › Toolbars › Floating navigation off docks it as a bar across the bottom (`appearance.toggleFloatingNavigation`). The title bar keeps the drawers' buttons, the title and the view | M | done |
| M2 | Ribbon as a bottom-sheet menu | ≡ lists the ribbon's commands; Interface › *Ribbon*: reorder (handle), remove (×), *quick access item* (default "open the menu"; a long press opens the menu) | done (2026-11-22): ≡ in the navigation bar shows the ribbon's buttons in a sheet (M9); they are ordered, removed and added in Settings › Toolbars (a row each: ↑ ↓ ×, "+ Add command…"); Settings › Toolbars › Quick access item (`appearance.setRibbonQuickAccess`): one of the ribbon's commands runs on a tap, ≡ showing its icon, a long press still opening the menu; none at first (a tap opens the menu) | M | done |
| M3 | Pull-down quick action | Pulling the note down when already at its top runs a configurable command (default: the command palette) | done (2026-11-22): a finger pulling a note shown from its top down 80 points runs the quick action, the command palette at first (Settings › Toolbars › Quick action, `appearance.setQuickAction`: a command the palette offers that needs nothing more); on Android and on a computer's touch screen | S | done |
| M4 | Configurable mobile toolbar | Ordered list (drag, ×, "+ Add command…", about 60 suggestions). Default: Undo, Redo, Internal link, Embed, Tag, Attachment, Toggle heading, Bold, Italic, Strikethrough, Highlight, Code, Quote, Comment, Insert link, Bullets, Numbers, Checkbox, Indent, Unindent, Configure. A scrolling pill above the keyboard | done (2026-11-22): Settings › Toolbars › Mobile toolbar, an ordered list (↑ ↓ ×, "+ Add command…" among the commands with an icon that a tap runs), Obsidian's list at first but for Tag and Attachment (no command writes a `#`; Add Attachment needs the computer's file dialog); the bar's last button opens the list (`appearance.setMobileToolbar`). Rows moved by buttons, not dragged | M | done |
| M5 | Full screen while reading | Interface › *Full screen* (on): the top and bottom bars hide when scrolling down | done (2026-11-22): Settings › Toolbars › Full screen on scroll, on at first (`appearance.toggleFullScreenOnScroll`): on a narrow window the title bar, the navigation and the status bar hide while the note scrolls down, and come back when it scrolls up or reaches its top | S | done |
| M6 | Back twice to quit | A toast "Press Back again to exit" | done (2026-11-22): the first press shows the notice (a pill over the top, the style tree's `notice`), a second within 2 seconds quits | S | done |
| M7 | Drawers with a view switcher | Left: one view at a time picked in a pill at the bottom (Files, Search, Tags, All properties, Bookmarks); its foot: vault ▾ (Manage vaults…), "N files, M folders", ⚙. Right: Backlinks, Outgoing links, Outline, Footnotes; its foot: the note's name, "67 words, 389 characters", Sync. About 84 % of the width | drawers without switcher or foot | M | 2 |
| M8 | Tab switcher as a grid | Rendered thumbnails with ×, + at the bottom, "N tabs ▾" (New tab, Reopen closed tab), Done | a list | M | 2 |
| M9 | Menus as bottom sheets | Grouped cards, the destructive item last in red, sub-menus that slide in with ‹. A note's ⋮: Close · Backlinks in document, Reading view, Source mode · Pin, Rename, Move file to…, Bookmark…, Merge entire file with…, Add file property, Export to PDF · Find…, Replace… · Copy path › (Obsidian URL / from vault folder) · Version history, Start presentation, Open linked view › (local graph) · Share · Delete file | done (2026-11-22): on a narrow window every menu is a sheet (`menu.sheet` in the style tree): risen from the foot of the window, across it, over the window dimmed; a submenu takes its place with ‹ and its name on top to come back; a command chosen, or a tap outside, puts it away; Delete last in red as before. Left: the cards' grouping, and the note's ⋮ rows Obsidian has and Pyrite lacks | M | done |
| M10 | Share (Android share sheet) | A command, and in the note and file menus | done (2026-11-24): `file.share`, in the palette and a file's menu, where the system has a share sheet; Android's `ACTION_SEND` as text (the name as subject, the Markdown as body; cut at a line's end over 400 KiB). A file other than a note isn't shared (Android wants a `FileProvider`, Java) | M | done |
| M11 | Long press on a file | Header: name, "Last modified / Created"; then New tab · Duplicate, Move, Bookmark, Merge · Copy path › · History, Presentation · Share · Rename, Delete | done (2026-11-22): a long press (a right click) on a file in the explorer or the graph: its name, "Last modified at …" and "Created at …" (`.detail` rows), then open, Make a copy (`file.duplicate`, new: `Plan 1.md` beside it), Move, Bookmark, Copy path ›, local history, Rename, Delete. Left: Merge with another file from its menu, Presentation, Share (M10) | S | done |
| M12 | Long press on a link | Selects the word; a sheet: the link's title, "Create this file", "Edit link" | done (2026-11-24): a long touch (a right click, the keyboard's menu) on a link: its target heads the menu, then Open link, Open in new tab, Open to the right, or Create this file when its note doesn't exist; Edit link selects the target written; the note's rows follow | S | done |
| M13 | System selection handles and text bar | Android's handles; in Reading view the system's bar: Copy, Share, Select all, ⋮, Translate | no handles | L | 1 |
| M14 | Input at the bottom | Palette and quick switcher: field at the bottom, results above, fuzzy matches in bold, recent first; the switcher has a "create" button | done (2026-11-24): on a narrow window the palette and the Quick Switcher sit at the bottom, over the keyboard, their field under the list, the window's width; recent commands first (pinned ones before); the characters a query matched in bold (`palette span.match`, as everywhere); a name no note has, a last row "Create …" (in the folder typed before a `/`), which Enter takes when it is alone | S | done |
| M15 | Pinned commands in the palette | Settings › Command palette: Pinned commands, + Add | done (2026-11-22): Settings › Command palette › Pinned commands, an ordered list; the palette lists them first, then the recent ones (`workspace.setPinnedCommands`) | S | done |
| M16 | Quick switcher options | Show existing only (off), Show attachments (on) | absent | S | 3 |
| M17 | Page preview, per source | "Require Ctrl…"; one switch per source (Search/Backlinks/Outgoing ✓, Preview ✗, Editor ✓, Tab header ✓, Files ✓, Properties ✓, Bookmarks ✓, Outline ✓, Bases ✓, Graph ✓) | left aside (#19) | S | 3 |
| M18 | Canvas settings | Default folder, wheel = pan, Ctrl+drag = menu, card labels = always, snap ×2, zoom threshold 100 % | snapping only | S | 3 |
| M19 | Canvas by touch | A help card when empty ("drag, pinch, tap and hold"); right column: ⚙ ⟳ fit − undo redo; long press: Add card / note / media / web page, Create group, Align, Read-only; a chosen card: floating bar (delete, colour, zoom, edit) | to check by touch | M | 2 |
| M20 | Bases on mobile | "View ▾", ⚙, 🔍, +; ⚙ opens a "Display" sheet: Filter ›, Sort ›, Group ›, Properties (n) ›, Results (n) › | the desktop bar | M | 2 |
| M21 | Live table while typing | A typed header row + Enter becomes a table editor (handles, +); in source mode, columns aligned with spaces | to check | M | 2 |
| M23 | Delete attachments: three choices | **Ask every time** / Always / Never | done (2026-11-22): the three choices, ask by default (the old switch on reads as Always, off as Ask); the note goes, then the window asks whether its own attachments go too (`attachmentsLeft`) | S | done |
| M24 | Default file to open: four choices | **Last opened** / New note / Specific file / Today's daily note | done (2026-11-22): the four choices (`files.setDefaultFile {"open": …}`; Specific file lets the user pick the note); the chosen note opens after the tabs that come back, in a tab of its own; an old path alone reads as Specific file | S | done |
| M25 | Attachment location: four choices | **Vault root** / Same folder / Subfolder under current folder / Specified folder | done (2026-11-22): the four choices (`files.setAttachmentFolder {"location": …}`), the subfolder's name or the folder in a field under the choice (`attachments` by default); saved as before (`""`, `./`, `./name`, `folder`), so old values read on | S | done |
| M26 | Update internal links | **Off** by default (asks each time) | done (2026-11-22): off by default, the window asks once the file moved (Update focused, Escape leaves them; `linksLeft`, `vault.updateMovedLinks`); a vault saved before keeps its switch; Rename Heading always takes its links | S | done |
| M27 | Editing status in the status bar | On: shows and changes the mode | absent | S | 3 |
| M28 | Quick font size adjustment | Ctrl+wheel or pinch (off) | done (2026-11-22): Settings › Appearance › Quick font size adjustment, off at first (`appearance.toggleQuickFontSize`): on, Ctrl+wheel or a pinch over the note makes its text a pixel larger or smaller for each tenth gathered | S | done |
| M29 | Fonts as ordered lists | Interface, text, monospace: a page each, the system's fonts, each name in its font | a menu | S | 3 |
| M30 | Keychain (secrets) | Secrets (API keys) for plugins | absent (#14) | M | 3 |
| M31 | Hotkey filters | Search, ⌨ (search by key), chips All / Assigned / Assigned by me / Unassigned | to check | S | 3 |
| M33 | File recovery | 5 min / 7 days, [View], Clear history | check "clear" | S | 3 |
| M34 | Note composer template | `{{content}}`, `{{fromTitle}}`, `{{newTitle}}`, `{{date:…}}`; Confirm merge ✓ | template not done | S | 3 |
| M35 | Manage vaults | Create: name + *Device storage* (recommended, seen by other apps) or *App storage*; open a folder as vault; set up Sync | done (2026-11-24): a vault in the device's storage is read once the access to all files is given, which Pyrite asks for (a window, then Android's setting); Manage vaults… › Create new vault…: a name, then Device storage (Documents, recommended; the access asked first) or App storage, the folder it makes said before Create; on a computer, in the folder the picker names (`vault.create`). Left: Sync's setup (no Sync) | M | done |
| M36 | Empty tab | New note, New base, New canvas, "Go to file" | done (2026-11-22): on a touch screen, an empty tab offers a new note, a new base, a new canvas and Go to file, without shortcuts (a computer's: a new note, Go to file, Close, with them) | S | done |
| M37 | Graph time-lapse | Obsidian has it: a command and an *Animate* button | the inventory called it beyond Obsidian: corrected | S (doc) | done |
| M38 | Slow startup alert | General › Advanced (off) | absent | S | 3 |
| M39 | Deleted files on mobile | `.trash` (default) / Delete permanently | done (2026-11-25): on Android and iOS, Deleted files offers the vault's `.trash` and "for good" only; a vault set to the system's trash on a computer deletes into its `.trash` there, and the setting shows it | S | done |
| M40 | Mobile commands | Toggle keyboard, Focus on editor, Configure quick action, Configure mobile toolbar, Share | Configure mobile toolbar and Configure quick action done (2026-11-22: `appearance.setMobileToolbar` and `appearance.setQuickAction` without parameters open their setting); Share done (2026-11-24, M10); the others absent | S | 2 |
| M41 | A plugin turned on adds its ribbon button | Unique note, recorder, workspaces, random note | to check | S | 3 |
| M42 | Side panels by a swipe (owner's request, 2026-11-22) | A finger swiped right over the note opens the left drawer, left the right one; swiped back, it closes (see *Mobile ergonomics* 3) | done (2026-11-22): a finger swiped 60 points sideways over a note (or an empty tab) pulls the panel on the side it comes from, or pushes away the one on the side it goes to; an open drawer closes swiped back, over it or beside it. On Android and on a computer's touch screen (the docked panels; not swiped from a docked panel, whose files a finger drags into a note). Up or down first, it scrolls; two fingers, it is a pinch; not over a canvas or a graph, which pan. A finger on a computer's touch screen now scrolls the note instead of selecting, as on a phone. Since 2026-11-24 (the owner's request) a drawer follows the finger: it comes out or goes under it, the note dimming as it comes; let go, it ends as the finger flung it, else the nearer, and slides there (a docked panel changes once let go) | M | done |

## Commands seen in Obsidian 1.15.1's hotkey list and believed absent from Pyrite

Matched by meaning, by hand: Show formatting (meaning to confirm), Toggle line numbers, Toggle
readable line length, Toggle keyboard, Toggle default mode for new tabs, Change theme…, Configure
quick action, Configure mobile toolbar, Create note in current tab, Workspaces: save and load
another workspace, Close all other tabs, Focus on editor, Edit file title (F2), Share, Reload app
without saving, Remove heading.

Default hotkeys to note: `Ctrl+;` (add property), `Ctrl+L` (checkbox), `Ctrl+D` (delete
paragraph), `Ctrl+E` (editing ↔ reading), `Alt+Enter` (follow link), `Ctrl+Enter` (link in a new
tab), `F2` (file title), `Ctrl+Shift+N` (note to the right), `Ctrl+Shift+T` (reopen tab),
`Ctrl+9` (last tab).

## Settings defaults of a new vault (Obsidian 1.15.1, Android)

- **General**: language; Advanced › Notify if startup takes longer than expected: off. No automatic updates on mobile.
- **Appearance**: base theme Adapt to system / Light / Dark; accent colour; themes; CSS snippets; interface, text and monospace fonts (a page each); font size 16; quick font size adjustment off.
- **Interface**: Full screen on; Floating navigation on; Ribbon (quick access item: open the menu; ordered list); Mobile › Configure quick action (default: open the command palette); Configure mobile toolbar.
- **Editor**: default mode for new tabs Editing / Reading; default editing mode Live Preview / Source; editing status on; inline title on; readable line length on; strict line breaks off; properties in document Visible / Hidden / Source; fold heading on; fold indent on; line numbers off; indentation guides on; right to left off; spellcheck on; auto-pair brackets on; auto-pair Markdown on; smart lists on; use tabs on, tab size 4; convert pasted HTML on; Vim off (per device on mobile).
- **Files and links**: default file to open Last opened; always focus new tabs on; new notes Vault root / Same folder / Specified folder; attachments Vault root / Same folder / Subfolder / Specified folder; new link format Shortest / Relative / Absolute; always update internal links off; use wikilinks on; detect all file extensions off; confirm deletion on; delete attachments Ask every time; deleted files `.trash` / permanently; excluded files; config folder `.obsidian`; allow URI callbacks off; rebuild cache.
- **Core plugins** (29): Web viewer ✗, Page preview ✓, Bases ✓, Canvas ✓, Slash commands ✗, Note composer ✓, Unique note ✗, Slides ✗, Audio recorder ✗, Workspaces ✗, Files ✓, Outgoing links ✓, Templates ✓, Word count ✓, Random note ✗, Daily notes ✓, Command palette ✓, Outline ✓, Publish ✗, Search ✓, File recovery ✓, Backlinks ✓, Quick switcher ✓, Bookmarks ✓, Sync ✓, Tags ✓, Footnotes view ✗, Properties view ✓, Graph ✓.
- **Plugin settings**: Web viewer (external links in Obsidian ✓, home page, DuckDuckGo); Canvas (see M18); Note composer (text after extraction: link to new file, template, confirm merge ✓); Unique note (prefix `YYYYMMDDHHmm`); Templates (`YYYY-MM-DD`, `HH:mm`); Daily notes (`YYYY-MM-DD`, folder, template; opening it at start is *Default file to open › Today's daily note*); Command palette (pinned commands); File recovery (5 min, 7 days); Backlinks (in document off); Quick switcher (M16).

## Mobile ergonomics, for Pyrite's Android version

1. The interface floats over the note: the drawer button at the top left, a pill at the top right (reading/editing, ⋮); the inline title is the title; with *Full screen* the bars hide while scrolling down.
2. When the keyboard opens the bottom bar hides and the toolbar floats above the keyboard. A new note selects its "Untitled" title; Enter goes to the body.
3. Gestures: swipe right opens the left drawer, left the right one; tapping the grey area closes. Pull down at the top: the quick action. Pull a settings sheet down: it closes. Back closes what is on top, then goes back in history, then asks a second press to exit.
4. Bottom sheets everywhere: grouped cards, destructive item last and red, sub-menus with ‹, a grab handle.
5. Fields at the bottom (palette, switcher, "/"), recent commands first.
6. Tabs: a thumbnail grid, no tab bar.
7. Text: a long press selects with native handles; in Reading view, the system's text bar. A checkbox ticks by touch in both views.
8. Tables become a table editor once the header row is typed.
9. Canvas: everything through long press; a help card when empty.
10. The drawers' feet stand in for a status bar: words, characters and Sync on the right; the vault and its counts on the left.
11. Targets: menu rows about 45 dp, round buttons about 48 dp (Pyrite's 44-point minimum agrees).
12. Toasts: a dark pill at the top.
13. An Obsidian defect seen in passing, not to copy: Back to an empty tab shows "Cannot open file """.
