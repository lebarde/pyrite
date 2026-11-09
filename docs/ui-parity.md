# UI parity

> **Last reviewed:** 2026-10-21 · **Last updated:** 2026-11-09 · **Change:** minor (the graph cycle) · **Target:** Obsidian 1.8.10

The interface of Obsidian 1.8.10 (menus, toolbars, panels, dialogs, shortcuts), compared with
Pyrite's. Compared side by side with headless screenshots; never with copied assets.

| Element | Obsidian 1.8.10 | Pyrite | State |
|---|---|---|---|
| Main window layout | ribbon, sidebars, tabs, editor, status bar | Pyrite's own title bar (no system frame on the desktop): the left panel's toggle, the icon, the tabs of the panes along the top, the view's button, the right panel's toggle, minimize / maximize / close (`window.*`); its empty part moves the window, a double click maximizes it, the edges resize it. The ribbon down the left side under the left toggle (new note, undo, redo, graph, Quick Switcher, daily note, new canvas, command palette), kept when the left panel collapses (then with Settings and Help at its foot); file explorer (left) ending with the vault switcher, Help and Settings; editor; backlinks (right); formatting bar (can be hidden; not in Reading view); status bar | 🟡 |
| File explorer | folders, notes, context menus | folders (collapsible, chevrons drawn in code) and notes, the open note highlighted, click opens; at the right of the vault's name, icon buttons: New note, New folder, Sort Files (name, last change or creation, each way; folders first, in name order; kept in the vault's options, `files.setSort`), Fold All / Unfold All; names sort without regard to case; context menu (new note, new folder, rename, delete with confirmation); no drag and drop yet | 🟡 |
| Open vault | vault switcher | in-app folder picker (vaults marked) with the recent vaults first (reopen, remove from list), the vault switcher at the foot of the left panel (the vaults opened so far, then Manage vaults…, the picker); the app starts in the last vault opened; `--vault DIR`, `--vault-here`, `--no-vault`, `pyrite DIR` (the vault DIR is in, else DIR as a temporary vault: nothing written in it) | 🟡 |
| Quick Switcher (`Mod+O`) | fuzzy note search | fuzzy search over names and paths (the name counts more), arrows, Enter opens | 🟡 |
| Backlinks | linked and unlinked mentions | linked mentions with their lines, rendered (links by their text, the link to the open note on the highlight colour; a click goes to the line), unlinked mentions (the name or an alias as a word, outside links and code; looked for when the section opens) with a Link action (`link.mentions`, `link.linkMention`); an Outgoing links pane (`workspace.showOutgoing`, `link.outgoing`): links (a click opens, or creates a note not there yet) and the notes named without a link, with Link | 🟡 |
| Bookmarks | notes, headings, folders, searches, groups; drag to reorder | a left pane (`workspace.showBookmarks`): notes, headings, folders, searches, in groups that nest and fold (`bookmark.addGroup`); a click opens, Mod+click in a new tab; dragging moves one next to another or into a group; the menu renames, moves up/down or removes; Bookmark in a note's menu; saved in `.pyrite/bookmarks.json`, a vault's Obsidian list read (never written), groups included; follow moves | ✅ |
| Page preview | a note shown on hovering its link | a popover in Reading view's rendering (`link.preview`): on resting on a link in Reading view, with Mod in a note being edited, on a panel's row or a graph dot; from the palette on the link under the caret; a click opens the note, Escape closes it; no settings for where it needs Mod | 🟡 |
| Random note | opens a random note | `nav.openRandomNote` (palette), never the open note | ✅ |
| Shortcuts | | `CommandSpec::shortcut` | 🟡 |
| Command palette | fuzzy search, arrows, Enter | fuzzy search with each command's icon; nothing typed: the five commands last run from it first (kept between sessions, in the user's cache folder), and not the keys' and agents' own (Move Left, Set Selection…), which a search finds; arrows, Page Up/Down scroll to the selection; Enter runs; required parameters asked for (JSON, prefilled with the example) | 🟡 |
| Editor: Live Preview | syntax hidden except on the caret's line | same, from `crates/render` runs (headings, emphasis, links and aliases, embeds, lists, to-dos drawn in code, quotes, code fences, comments, math as code) | 🟡 |
| Editor: Source mode, Reading view | `Mod+E` toggles Reading view | `workspace.toggleSourceMode`, `workspace.togglePreviewMode` (`Mod+E`); Reading view takes no typing | 🟡 |
| Editor: caret, selection, mouse | | caret and multi-line selection painted from the layout; click, Shift+click, drag; click a checkbox toggles it; click a rendered link (or Mod+click) follows it; Up/Down/Page Up/Page Down by visual rows; copy, cut, paste; IME commit | 🟡 |
| Theming | CSS on a DOM | coherent CSS subset on a style tree ([theming.md](theming.md)); light and dark; accent colour, text size and fonts as settings (commands, and in the settings window); bundled Liberation fonts with real bold and italic | 🟡 |
| Tables | rendered grid, source while editing | aligned cells on a column grid (left, center, right), header rule; source while the selection touches the table; no table editor yet | 🟡 |
| Tabs | tab bar, close buttons, new tab, empty tab, context menu, open in new tab, pinned and stacked tabs | tab bar themed by `tabbar` and `tab`: the active tab joins the note, long names cut with `…`, × on the active and the hovered tab, `+` for a new tab, middle click closes, context menu (Close, Close others); an empty tab offers New Note, Go to File, Close; Mod+click or middle click in the explorer, backlinks and on links opens a new tab; each tab keeps its scroll position; a tab can show the graph view; the open tabs come back with the vault, in their panes; Pin (a pin instead of the ×), Stack tabs (a strip for each tab on either side of the one shown, in place of Obsidian's sliding panes), tabs dragged along the bar | ✅ |
| Split panes | side-by-side and stacked panes | any number of panes (16 at most), side by side or one over the other, as a tree (`workspace.splitVertical`, `splitHorizontal`, the tab menu, Open Link in Split); each pane has its own tab bar; the panes without the focus paint their note, a click there gives them the focus; dragging the line between two panes resizes them (`workspace.resizeSplit`, at least 5 % each); a tab dragged onto another pane's bar or middle joins it, near an edge makes a pane on that side (what it would land on lights up); the panes come back with the vault, with their sizes | ✅ |
| Canvas | infinite board of cards and arrows | `.canvas` files (JSON Canvas): text cards (their Markdown rendered as in Reading view), note, picture, link and group cards, coloured, joined by arrows; pan, zoom, drag to move, corner to resize, side dots to draw arrows, double-click to add or write, Delete, undo/redo; Shift+click and a Shift+drag box select several cards, moved and removed together; a right click colours cards and arrows, and edits an arrow's label, ends and direction; a selected arrow's ends drag to other cards; every change a command and saved at once; web pages show as links, not embedded | 🟡 |
| Folding | arrows in the gutter | folded headings hide their section, ` …` marks them; no gutter yet | 🟡 |
| Status bar | word count, view mode, plugin items | word count, view mode, last message | 🟡 |
| `[[` suggestions | a note list while typing a link | the vault's notes under the caret while typing `[[`, ranked; headings after `#`, aliases after `\|`; Up/Down/Enter/Tab/Escape (`link.suggest`, `link.completeWikilink`) | 🟡 |
| Search pane | results by note with context | left panel view (Mod+Shift+F): query language (words, "phrases", `/regex/`, `OR`, groups, exclusions, `file:` `path:` `content:` `tag:` `line:` `block:` `section:` `task:` `match-case:`, `[property:value]`), notes with their lines, hits highlighted, a click opens the note on the hit; Replace in Vault (beyond Obsidian 1.8.10): what is highlighted, after a dialog that counts the matches and notes, each note's former text kept in File Recovery, the open note one undo step | 🟡 |
| Tags, outline | tag pane with counts and nesting; outline of headings | tags pane (counts, nested, a click searches the tag), outline (by level, the caret's heading highlighted, a click goes there) | 🟡 |
| Properties view | a typed editor over the frontmatter | right panel view and top of the note (Settings › Editor › Properties in document: visible, hidden, source; Source mode shows the YAML): the name's type in a menu, for the whole vault; text, number, checkbox, date and date and time with a calendar, lists as pills (a tag's searches, a `[[link]]` opens its note), a warning on a value that isn't of the type; rename, ×, Add property with the vault's names; All properties with their counts, a click searches. No drag to reorder | ✅ |
| Embeds and attachments | pictures and notes shown in place; drop or paste files | pictures (png, jpeg, gif, webp, bmp; `\|width`), embedded notes and sections in a frame, missing names; drop a file to copy it into the attachments folder and embed it; no paste of clipboard images, no PDF or audio embeds yet | 🟡 |
| Settings | a settings window | a settings window (`Mod+,`, gear button) drawn from `workspace.openSettings`: General, Editor, Full screen, Files and links (new notes, attachments folder, links on rename), Templates, Graph, Appearance (scheme: light, dark or the system's; a light theme and a dark theme; accent colour, font size, fonts); CSS snippets (the files of `.pyrite/snippets/`, each with a switch; reload, open the folder), Hotkeys (every command filtered as you type, a click on its key then the new keys; a key another command has is taken only after asking; reset, remove; the menus, tooltips, palette and hints show the key chosen); each control at the right of its setting's name and description (on/off settings as switches), and runs the setting's command; saved in `.pyrite/` | ✅ |
| Graph view | global and local graph, filters, groups, forces, animation | global and local graph in the note's place (`Mod+G` and `Mod+Shift+G` walk the note and its two graphs, toolbar button), forces, node size, link thickness, text fade and arrows in its panel, colour groups by search, a local graph in the right panel (`workspace.showLocalGraph`), animated force layout (Barnes–Hut), drag dots, pan, zoom around the pointer, hover lights the neighbourhood, click opens (Mod+click: new tab; a missing note is created), filters (path, tags, missing notes, orphans, depth), colour per top-level folder (with a legend under the filters), labels over a halo of the background, switches for the filters, Replay, zoom buttons and commands, a note's context menu, a graph in its own tab, a time-lapse of the vault's growth with a scrubbable bar (`graph.timelapse`; animated SVG export); `graph.data` and `graph.exportSvg` for agents; no force sliders, query groups or local graph in the sidebar yet | 🟡 |
| Spell check | the system's or Chromium's dictionaries; misspelled words underlined; corrections in the menu | Settings › Spell check: on or off, a switch for each Hunspell dictionary found, Download Dictionary (a dialog says it goes to GitHub and what GitHub sees); a wavy line (`editor span.misspelled`), not in Reading view nor under the word being written; a right click offers corrections and Add to Dictionary | ✅ |
| Moving lines | Alt+Up/Down moves a line | `edit.moveLineUp`, `edit.moveLineDown`: the caret's line or the selection's | ✅ |
| Slash commands | `/` lists commands in the note | `/` at a word's start lists the commands that change the note, under the caret; on by default, no setting (Obsidian's is a core plugin, off by default) | 🟡 |
| Multiple cursors | Alt+click adds a cursor | Alt+click adds or removes one; Mod+Alt+Up/Down above and below; Mod+D the word, then its next occurrence; each caret and selection drawn; Escape keeps the main one | ✅ |
| Dragging text | a selection dragged moves the text | a drag from inside the selection moves it, with Mod copies it (`edit.moveSelection`); the place it lands shows as a caret | ✅ |
| Callouts | rendered in Live Preview and Reading: a tinted box per type, an icon and a title, foldable | a tinted box per type (Obsidian's types and aliases, `--callout-color`), the title written or the type's name, folded (`-`) ones show their title until the caret enters; no icon, no click to unfold | 🟡 |
| Code highlighting | coloured tokens in Live Preview and Reading | coloured tokens for 18 language families (keywords, strings, comments, numbers, types, functions, variables, keys), themed by `--code-*`; other languages plain | 🟡 |
| Footnotes | `[^1]` a raised number; Reading gathers the definitions at the end, numbered | the label raised; definitions in place as "label. text" (`p.footnote-def`) | 🟡 |
| Math, Mermaid | rendered in Live Preview and Reading | rendered in Live Preview, Reading and the PDF; flowchart, sequence, state, class, entity-relationship, Gantt and pie diagrams ([gaps.md](gaps.md) #18) | 🟡 |

None of these rows has been compared side by side with the reference application yet; the
evidence is Pyrite's own tests and headless screenshots.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-09 | minor | Graph: Mod+G and Mod+Shift+G walk the note and its two graphs |
| 2026-11-06 | minor | Canvas: colours, arrows edited, several cards |
| 2026-11-06 | minor | Graph: forces, display, colour groups, a local graph in the right panel |
| 2026-11-06 | minor | Spell check |
| 2026-11-06 | minor | Multiple cursors, dragging text |
| 2026-11-06 | minor | Slash commands |
| 2026-11-06 | minor | Moving lines |
| 2026-11-06 | minor | Page preview, bookmark groups |
| 2026-11-05 | minor | Pinned and stacked tabs, tabs dragged, panes reopened |
| 2026-11-05 | minor | Properties: typed fields, in the panel and on top of the note |
| 2026-11-05 | minor | Search pane: Replace in Vault; the row brought up to date |
| 2026-11-05 | minor | The explorer's sort orders; the palette's recent commands kept between sessions |
| 2026-11-05 | minor | Math and Mermaid row brought up to date |
| 2026-11-04 | minor | The formatting bar is hidden in Reading view |
| 2026-11-04 | minor | Settings: the descriptions take what the controls leave; sliders show their rail |
| 2026-11-04 | minor | Graph view: a legend of the colours, labels over a halo |
| 2026-11-04 | minor | File explorer: icon buttons, Fold All / Unfold All |
| 2026-11-04 | minor | Backlinks and search results: their lines rendered, links to the open note highlighted |
| 2026-11-04 | minor | Command palette: recent commands first, the keys' and agents' commands only when searched |
| 2026-11-04 | minor | Settings › Appearance: scheme with the system's, a light theme and a dark theme |
| 2026-10-23 | minor | One title bar (tabs, panel toggles, window buttons); the ribbon; the left panel's foot |
| 2026-10-22 | minor | Code highlighting, footnotes |
| 2026-10-22 | minor | Callouts rendered |
| 2026-10-21 | minor | Panes: any number, a tab bar each |
| 2026-10-21 | minor | Review: `[[` suggestions, settings and theming rows brought up to date; bookmarks, page preview, slash commands, callouts and math listed as missing |
| 2026-10-21 | minor | Split panes, canvas, Agent control window, PDF export |
| 2026-10-21 | minor | Search pane, tags, outline, properties, embeds, fuzzy palette |
| 2026-10-21 | minor | Graph time-lapse, Focus Mode |
| 2026-10-21 | minor | Context menus with icons, graph tabs and zoom, tabs reopened |
| 2026-10-21 | minor | Graph view |
| 2026-10-20 | minor | Toolbar of icons (SVG paths in code), formatting bar, settings window |
| 2026-10-20 | minor | Tabs: tab bar, empty tab, open in new tab |
| 2026-10-20 | minor | T1–T4: theming row |
| 2026-10-20 | minor | Missing elements listed (images, suggestions, search, tabs, properties, settings, graph) |
| 2026-10-21 | minor | Recent vaults in the vault picker, last vault reopened at launch |
| 2026-10-20 | minor | G5.2: explorer menus, vault picker |
| 2026-10-22 | minor | Bookmarks pane, random note |
| 2026-10-22 | minor | Backlinks pane: lines, unlinked mentions, Link |
| 2026-10-20 | minor | G5.1: file explorer, Quick Switcher, backlinks panel, autosave |
| 2026-10-20 | minor | G4.5: tables |
| 2026-10-20 | minor | G4.4: checkbox and link clicks, layout cache |
| 2026-10-20 | minor | G4.3: rendered editor (Live Preview, Source, Reading), themed chrome and palette |
| 2026-10-17 | major | First version |
