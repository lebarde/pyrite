# Behaviour parity with Obsidian 1.8.10

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-11-03 · **Change:** minor (Reading view doesn't edit the note) · **Target:** Obsidian 1.8.10

What Obsidian 1.8.10 does, observed black-box (the same input given to Obsidian 1.8.10 and to Pyrite,
results read back) and pinned by tests in `crates/engine/src/tests_behavior/` (one file per theme). When behaviour
changes, change it here and in the tests together. A row without a test is a wish, not parity.

## Editing

| Input | Obsidian 1.8.10's result | Test |
|---|---|---|
| Typing, deleting, formatting, Undo in Reading view | nothing changes: Reading view doesn't edit the note (switch back with Mod+E); a task's checkbox can still be ticked. Agents and the command line still run every command | `reading_view_doesnt_edit_the_note` (crates/ui) |
| Enter at the end of a heading | the new paragraph is Normal | `enter_at_the_end_of_a_heading_starts_a_normal_paragraph` |
| Enter inside a heading | both halves stay headings | `enter_inside_a_heading_splits_it_into_two_headings` |
| Enter in a list item or quote | the next line continues it: same indent and marker, next number, unchecked box (to confirm by observation) | `enter_in_a_list_item_continues_the_list` |
| Enter on an empty list item | the marker goes, the list ends (to confirm by observation) | `enter_on_an_empty_list_item_ends_the_list` |
| Type `## ` at a line start | the line is a heading: kinds follow the Markdown text | `typing_markdown_at_a_line_start_changes_its_kind` |
| Save a note after editing one line | every other byte is kept: line endings, list markers, indentation, frontmatter | `editing_one_line_keeps_every_other_byte_of_the_file` |
| Backspace at a paragraph start | joins it to the previous paragraph | `backspace_at_the_start_of_a_paragraph_joins_it_to_the_previous_one` |
| Type over a selection, then Undo | the selection comes back, still selected | `typing_over_a_selection_replaces_it_and_undo_brings_it_back_selected` |
| Up / Down (`caret.up`, `caret.down`) | the caret keeps its column on the next paragraph (the desktop editor moves by visual rows); at the first or last line it goes to the document's start or end | `up_and_down_keep_the_column_and_stop_at_the_ends` |
| Left with a selection | the caret goes to the selection's start | `left_with_a_selection_collapses_to_its_start` |
| Create note with wikilink, save and reopen | links and markdown formatting round-trip cleanly | `vault_vertical_slice_create_link_save_and_reopen` |
| Bold on a selection (`Mod+B`) | Markdown markers around it: `**word**`, the selection covers the word and its markers | `bold_wraps_the_selection_with_markdown_markers` |
| Bold again on wrapped text | the markers are removed, the selection stays on the word | `bold_again_removes_the_markers_and_keeps_the_selection` |
| Heading with Select All | every paragraph touched by the selection changes kind | `heading_with_select_all_changes_every_paragraph` |
| Bullet list on selection (`Mod+Shift+8`) | prefixes touched paragraphs with `- `, toggles off on uniform list | `bullet_list_adds_the_markdown_prefix_and_keeps_the_selection` |
| Partial selection in list item | prefixes paragraph with `- `, selection stays on selected text | `a_partial_selection_inside_a_list_item_prefixes_the_whole_paragraph` |
| Numbered list and blockquote | prefixes with `1. ` or `> `, replacing previous prefix | `numbered_list_and_blockquote_apply_to_every_paragraph_touched` |
| Task list and toggle task (`Mod+Shift+Enter`) | prefixes with `- [ ] `, toggle flips checkbox to `- [x] ` | `task_list_creates_uncheked_items_and_toggle_flips_the_checkbox` |
| Click a to-do checkbox (`format.toggleTask` with `block`) | only the box's mark changes, list marker and caret stay | `toggling_a_task_by_block_changes_only_its_mark` |
| Click a rendered link / `Mod+Enter` (`link.followLink`) | the link under the pointer (or caret) opens, resolved in the vault by path then note name; `#heading` kept as the anchor; web links open in the browser | `follow_link_uses_the_link_at_the_position_and_resolves_in_the_vault` |
| Change the appearance with a vault open | saved in the vault's settings folder (`.pyrite/`), restored when the vault opens; never blocks the change | `appearance_settings_are_saved_in_the_vault`, `appearance_changes_apply_even_when_they_cannot_be_saved` |
| New Note (`Mod+N`) with a vault | creates `Untitled.md` (`Untitled 1.md`…; the name is the "Name of new notes" setting) in the vault or folder and opens it in a new tab (an empty tab takes it; owner's choice); the inline title has the focus, its name selected: typing replaces it, Enter renames the file | `new_note_creates_an_untitled_file_in_the_vault`, `a_new_note_opens_in_a_new_tab`, `new_notes_take_the_name_setting`, `a_new_note_selects_its_title` (crates/ui) |
| Command palette | `Mod+P` (as in Obsidian) and `Mod+Shift+P` | `shortcuts_are_unique` |
| The formatting bar (Pyrite's own; Obsidian has none) | in the focused pane's frame, over a note: above it by default, under it or hidden (Settings › Editor, `appearance.setFormatBar`), saved in the vault | `the_formatting_bar_sits_in_the_notes_frame` (crates/ui), `every_setting_is_a_command_that_accepts_its_values` |
| Shortcut hints (Pyrite's own, after Zellij's bar) | the status bar's right end shows up to six keys useful where the user is: the note being edited, text selected, the caret on a link or a task, Reading view, an empty tab, the graph (Mod+Shift+G: the vault's graph ↔ the note's), a canvas; each key is its command's shortcut, a click runs it; Settings › General › Show shortcut hints (`appearance.toggleHints`); agents read them with `workspace.hints` | `shortcut_hints_follow_the_context`, `the_status_bar_teaches_the_shortcuts` (crates/ui) |
| Delete a note | it moves to the vault's `.trash/` folder; outside a vault, deleting for good needs `permanent` | `deleting_a_note_moves_it_to_the_vault_trash` |
| Copy, Cut, Paste | the selection goes to the clipboard; paste replaces the selection | `copy_cut_and_paste_use_the_session_clipboard` |
| Open today's daily note | `YYYY-MM-DD.md` at the vault root, created if missing (today on the local clock; UTC on the web) | `the_daily_note_is_created_once_then_opened` |
| Code block on selection (`Mod+Shift+C`) | wraps selection in ```` ``` ```` fences; toggle off removes fences | `code_block_wraps_the_selection_in_a_markdown_fence` |
| Toggle Fold (no shortcut: `Mod+Up` moves by paragraph), Fold All, Unfold All | folds/unfolds heading section under caret, or all headings | `toggle_fold_and_fold_all_unfold_all` |
| `Mod+Left` / `Mod+Right` (macOS: `Alt`) | the caret skips spaces, then one word (letters, digits, `_`) or one run of punctuation; at a paragraph's end it goes to the next paragraph; `Shift` extends (confirmed by the owner) | `word_moves_skip_spaces_then_one_word_or_punctuation_run` |
| `Mod+Up` / `Mod+Down` | the caret goes to the start of the paragraph (source line), else the previous one / the next one's start, over blank lines; `Shift` extends (owner's request, confirmed) | `paragraph_moves_go_to_paragraph_starts_over_blank_lines` |
| `Mod+Backspace` / `Mod+Delete` (macOS: `Alt`) | delete back to the word's start / up to its end; at a paragraph's edge, join the paragraphs; a selection is deleted instead | `delete_word_backward_and_forward` |
| Click an unresolved link | the note is created empty and opened: at the link's path when it names folders, else in the folder for new notes (the "Default location for new notes" setting) | `following_an_unresolved_link_creates_the_note` |
| New Tab (`Mod+T`), Next / Previous Tab (`Ctrl+Tab`, `Mod+PageDown` / `Ctrl+Shift+Tab`, `Mod+PageUp`, wrapping), `Mod+1`…`Mod+8`, `Mod+9` (last) | each tab keeps its note, caret and undo history; the note left is saved; a new tab is empty and offers New Note, Go to File, Close | `tabs_keep_their_note_selection_and_history` |
| Mod+click a note in the explorer or the backlinks, or middle-click it; Mod+click a rendered link (`newTab`) | the note opens in a new tab after the active one (an unresolved link creates its note) | `a_link_opens_in_a_new_tab` |
| Close Tab (`Mod+W`, the tab's ×, middle click), Close Other Tabs, Reopen Closed Tab (`Mod+Shift+T`) | the note is saved; the tab on the right becomes active, else the one on the left (to confirm by observation); closing the last tab leaves an empty one; reopen brings back the most recently closed note | `closing_tabs_saves_and_can_be_undone` |
| Close a tab holding a new note with no file | refused unless `discard`: the unsaved note waits in its tab | `an_unsaved_new_note_survives_tab_changes` |
| Rename, move or delete a note open in a tab | the tab follows the new name or folder; deleting closes the tab | `tabs_follow_renamed_and_deleted_notes` |
| A note's name (inline title, Rename dialog, `file.rename`) | `/ \ : * ? " < > \|` can't be typed: the character is left out and the reason shows under the field; `file.rename` refuses such a name; a name made elsewhere that holds one stays as it is | `the_inline_title_refuses_a_slash`, `renaming_refuses_characters_a_name_cant_hold` |
| Rename or move a note or a folder ("Automatically update internal links", on by default; `updateLinks` per call) | every wikilink and embed to a moved note is rewritten: only its target as written changes (heading, alias, spacing and the rest of the file stay byte for byte, frontmatter included); the new target is the note's name when it is unique, else its path, and a path when the old link spelled one; notes open in tabs show the new text. Markdown links (text in brackets, then the path in parentheses) count as links (backlinks, graph; followed from the note's folder first) and are rewritten keeping their spelling (relative, from the root, a name; `.md` or not; `%20` or `<…>`); a moved note's relative links still lead where they did | `renaming_a_note_updates_the_links_to_it`, `moving_a_folder_updates_the_links_into_it`, `markdown_links_follow_renames_and_moves` |
| Type `[[` | the vault's notes are listed under the caret for what follows (name starting with it first, then a word of it, then containing it, then the path; up to 10); typing narrows; Up / Down choose (wrapping), Enter or Tab writes the shortest link (the name, or the path when two notes share it) and `]]` (an existing `]]` after the caret is reused); Escape closes the list until another link is started; no list after `#` or `\|` (headings and aliases not suggested yet) | `typing_a_link_suggests_notes_and_completes_it`, `typing_a_link_offers_the_notes` |
| Insert Template (palette: the template folder's notes to choose from) | the template's body replaces the selection, one undo step; `{{title}}` (the note's name), `{{date}}` / `{{time}}` (the Templates formats, `YYYY-MM-DD` and `HH:mm` by default, local time), `{{date:FORMAT}}` / `{{time:FORMAT}}` with Moment tokens (`YYYY MM DD dddd MMMM Do HH mm ss A`, `[text]`); other `{{…}}` stay; the template's properties join the note's, the note's own values win | `a_template_is_inserted_with_its_placeholders_filled`, `insert_template_offers_the_templates` |
| New Note, or a link to a missing note, with "Default location for new notes" | vault folder (default), the open note's folder, or a chosen folder (created if needed); an explicit `folder` wins; a link naming folders creates its note there | `new_notes_go_where_the_setting_says` |
| Open a vault (the picker) | Pyrite's own (Obsidian shows the system's dialog): a path field with the folders completing it (`vault.completeFolder`: those starting with the typed name first); Up/Down choose, Tab goes into the folder, Enter opens it as the vault, Escape closes; recent vaults first; "Open folder as vault…" opens the system's dialog (the XDG portal on Linux, on its own thread) | `folder_paths_complete_as_they_are_typed`, `the_vault_picker_opens_a_folder`, `the_vault_picker_offers_the_system_dialog` (crates/ui) |
| Insert Markdown Link | formats as standard Markdown link using selected text or `text` param | `insert_markdown_link_wraps_or_inserts_markdown_link` |
| Insert Embed | formats as `![[target#heading]]` transclusion wikilink | `insert_embed_formats_as_transclusion_wikilink` |
| Add, edit and remove frontmatter properties and tags | updates note metadata and YAML frontmatter properties | `frontmatter_property_and_tag_manipulation` |
| Search & replace in file, tag search, and quick switcher | finds/replaces occurrences in document, queries vault notes and tags | `search_and_replace_in_file_and_quick_switcher` |
| Link extract & split, global search, file reveal & palette | refactors notes to link, performs vault-wide search, exposes palette | `link_refactor_and_split_and_global_search_and_workspace_commands` |
| The window's title bar and the ribbon | one bar at the top: the left panel's toggle above the ribbon, Pyrite's icon (no ground of its own), the tabs of each pane along the top over that pane (a pane under another keeps its own tab bar), the view's button, the right panel's toggle, minimize / maximize or restore / close; the toggles collapse the panels (`workspace.toggleLeftSidebar`, `workspace.toggleRightSidebar`), the ribbon stays (Settings and Help at its foot while the left panel is collapsed); the left panel ends with the vault switcher (the vaults opened so far, the open one first, then Manage vaults…), Help (`workspace.openHelp`: the main commands and their shortcuts) and Settings | `the_title_bar_holds_the_tabs_and_the_panel_toggles`, `panes_along_the_top_have_their_tabs_in_the_title_bar`, `the_ribbon_opens_the_daily_note_and_a_new_canvas`, `the_left_panel_ends_with_the_vault_switcher_help_and_settings`, `the_window_buttons_minimize_maximize_and_close`, `window_buttons_and_help_are_commands` |
| Canvas: Add media from vault | the vault's pictures, PDFs, sounds and videos to choose from; the one chosen is a file card at the view's centre (`canvas.addMedia`); the board's buttons are large | `a_canvas_adds_a_medium_of_the_vault`, `the_canvas_adds_a_medium_of_the_vault` |
| Graph button in the ribbon | the open note's local graph (depth: Settings › Graph, 2 by default), else the whole vault's; Mod+click opens the whole vault's in a new tab; over a graph it closes it; without a vault the view explains what it will show and offers to open one | `the_graph_button_opens_the_local_graph_of_the_open_note`, `the_graph_button_menu_and_zoom`, `the_graph_view_without_a_vault_explains_itself` |
| Zoom the graph | scroll or pinch around the pointer; `graph.zoomIn` / `graph.zoomOut` / `graph.zoomToFit` (Mod+= / Mod+- / Mod+0, or + - 0 over the graph, the background's menu, the buttons) ease the view | `zoom_commands_ask_the_graph_view_to_zoom`, `the_graph_button_menu_and_zoom` |
| Right-click a note (graph dot or explorer) | a menu headed by its name: Open in new tab, Rename…, Move file to… (a folder from the palette), Copy path › As Pyrite URL (`pyrite://open?vault=…&file=…`) / From vault folder / From system root, then Delete file (danger colour, confirmed, to `.trash`); every row shows its command's icon | `notes_paths_are_copied_and_notes_moved_into_folders`, `the_graph_button_menu_and_zoom` |
| Switch to another vault | the open vault's edited notes are saved and its tabs close (they stay saved in it and come back when it opens again); the new vault's tabs come back, else one empty tab; Reopen Closed Tab can't bring back the old vault's notes; a new note with no file stops the switch (`"discard": true` gives it up) | `switching_vaults_closes_the_old_vaults_tabs`, `switching_vaults_keeps_an_unsaved_note_without_a_file`, `the_left_panel_ends_with_the_vault_switcher_help_and_settings` |
| Reopen the vault | the tabs left open (notes, graphs) come back, the active one active, notes that are gone skipped (Settings › General › Reopen tabs at startup; the desktop app only: scripts and agents start empty, or run `workspace.restoreTabs`) | `the_tabs_come_back_when_the_vault_opens_again` |
| F11 (`workspace.toggleFullscreen`) | full screen; Settings › Full screen: Normal (the whole window) or Focus Mode (only the note; Escape leaves it). Focus Mode options: dim the other paragraphs (off by default), allow deleting (on; off: Backspace, Delete, Cut and Undo do nothing and typing over a selection adds after it), keep the line centred (off: the caret's line stays where scrolling leaves it, toward the bottom) | `full_screen_and_focus_mode_without_deleting`, `focus_mode_shows_only_the_note` |
| Search pane (Mod+Shift+F, the selection as the query) | words must all appear, `"phrases"`, `/regex/`, `OR`, `( … )` groups, `-` excludes a word or a group, `path:`, `file:`, `content:`, `tag:` (nested tags too), `line:`, `block:`, `section:`, `task:`, `task-todo:`, `task-done:`, `match-case:`, `ignore-case:`, `[property]`, `[property:value]`; an invalid regex says why; the open note is searched as edited; each note lists its lines with the hits highlighted; a click on a line opens the note with the hit selected | `outline_search_switcher_and_tags`, `search_tags_outline_and_properties_panels` |
| Palette, Quick Switcher | fuzzy: letters in order, word starts and runs first; the note's name counts more than its folder | `letters_in_order_match_and_better_matches_score_higher` |
| `[[Note#` / `[[Note\|` | the note's headings / aliases are suggested (`[[#`: the open note's); Enter writes `Note#Heading` / `Note\|alias` | `typing_a_link_suggests_notes_and_completes_it` |
| Outline, tags, properties panels | outline: headings by level, the caret's highlighted, a click goes there; tags: counts, nested under parents, a click searches `tag:#…`; properties: edit (Enter), × removes, Add property | `search_tags_outline_and_properties_panels` |
| Live Preview, the caret in a line | only the syntax of the element the caret (or the selection) touches shows: the `**` of the bold word it is in or against, a link's brackets while it is in the link, `$` around the formula; a list's `- ` (a heading's `#`, a quote's `>`, a task's `[ ]`) while the caret is in it (`X- item`, `-X item`), the bullet once past it (`- Xitem`); the rest of the line stays rendered. Callout titles, tables and `$$` blocks show their source while the selection touches them | `live_preview_shows_the_syntax_the_caret_touches` (crates/render) |
| Settings › Editor › Strict line breaks (off by default) | off: every line break shows, as typed (each line is a paragraph in the PDF). On: Reading view and the PDF join a paragraph's lines with a space, as Markdown does; a line ending with two spaces (or `\`) breaks, a blank line starts a paragraph, headings, list items, quotes, tables, fences and `$$` never join; the editing views keep the lines as typed; `document.render` marks `joinsNext` | `paragraph_lines_join_under_strict_line_breaks` (crates/render), `strict_line_breaks_join_a_paragraphs_lines` (pdf), `strict_line_breaks_join_a_paragraphs_lines_in_reading_view`, `strict_line_breaks_join_lines_in_reading_view` (crates/ui) |
| Embeds `![[picture.png]]`, Markdown images, `![[Note#Heading]]` | Live Preview and Reading show the picture (`\|300`: its width) or the note's section in a frame under the line, in its place when the line holds only embeds and the caret is elsewhere; Source mode shows the text; a missing name says so | `pictures_and_notes_are_embedded`, `attachments_are_added_and_embeds_resolve` |
| Click a foldable callout's title (`> [!type]-` folded, `> [!type]+` open) | the callout folds or unfolds in the view; the note's text keeps its `-` / `+` (nothing to save or undo). Reading view: anywhere on the title; Live Preview: on its icon or chevron (elsewhere the click places the caret, which opens the callout and shows its source); a callout without `-` / `+` doesn't fold. `format.toggleCalloutFold` does the same headless (to confirm by observation) | `clicking_a_callout_title_folds_it_without_editing_the_note`, `callouts_show_their_title_and_fold` |
| Footnotes in Reading view | references show numbers in the order of first reference (`[^note]` → 1, 2, 3…); the definitions are gathered at the end under a rule, in that order, each with a way back (↩, a click goes to the reference; a click on a number goes to its note); definitions nothing refers to are left out; Live Preview keeps the labels and the lines in place (to confirm by observation) | `reading_view_numbers_footnotes_by_first_reference`, `reading_view_gathers_footnotes` |
| Drop a file on the window | copied into the attachments folder (Settings › Files and links: a folder, or `./` under the note's), under a free name, embedded at the caret | `attachments_are_added_and_embeds_resolve` |
| Graph time-lapse (`graph.timelapse`, the graph's background menu or button) | the dots appear in the order the notes were made (`created`, else `date` in the frontmatter, else the file's date; equal dates grow out from the most linked note), each from the linked note born before it; its lines grow toward it; the bar shows the month and the notes so far; click or drag the bar to go there (pauses), Space plays or pauses, Escape or × stops, it ends by itself 3 s after the last note; pacing is half by rank, half by date | `the_time_lapse_replays_the_vault_growing`, `a_vault_without_dates_grows_from_its_hub`, `the_time_lapse_plays_pauses_and_ends` |
| Mermaid diagrams (```` ```mermaid ```` fences) | Live Preview shows the diagram in place of the code while the selection is outside the fence (a click on it puts the caret in, showing the source); Reading view always shows it, Source mode never; a diagram that can't be drawn shows "Mermaid: line N: why" instead. Drawn: `flowchart`/`graph` (TB/TD/BT/LR/RL, every node shape, solid/dotted/thick/invisible edges with arrow, circle and cross ends, labels, chains, `&`, subgraphs), `sequenceDiagram` (participants, actors, messages, notes, `loop`/`alt`/`opt`/`par`/`critical`/`break`/`rect`, `autonumber`), `pie`; other types say they aren't supported yet. Colours come from the theme; `classDef`/`style` are ignored. `document.exportMermaid` gives agents the SVG | `mermaid_fences_show_their_diagram`, `agents_export_diagrams`, `crates/render/src/mermaid/tests.rs` |
| Export to PDF (`file.exportPdf`) | the note as in Reading view on A4 (or Letter) pages, set like a book by default (`typeface: "serif"`: Libertinus Serif for the text, Libertinus Sans for the headings; `"sans"`: Liberation Sans throughout; prose justified, its last line ragged; typographic apostrophes outside code; inline code a little smaller): its name as a title unless it starts with one, headings, emphasis, code, highlights, links, lists, tasks, quotes, code blocks (highlighted in the theme's `--code-*` colours, light scheme), callouts (their colour's bar, tint and title), footnotes (numbered, gathered at the end), rules, Mermaid diagrams (vector paths); text searchable; next to the note by default; pictures embedded alone on a line are drawn (at the width asked for, never wider than the text); `pageNumbers` prints "n / N" at each page's foot | `notes_are_exported_to_pdf`, `a_note_becomes_a_valid_pdf`, `code_callouts_and_footnotes_are_printed_in_colour`, `mermaid_diagrams_are_drawn`, `pictures_and_page_numbers`, `prose_is_justified_with_typographic_apostrophes` |
| Split right / down (tab menu, `workspace.splitVertical`, `splitHorizontal`) | a new pane with a new tab beside or under the focused one, as many as wanted (16 at most); each pane has its own tab bar; a new tab opens in the focused pane; Next/Previous Tab cycle in the pane; a pane whose last tab closes goes; Mod+Alt+Right goes to the next pane; Close Split puts every tab in one pane; Open Link in Split (Mod+Alt+Enter) opens the link in a new pane on the right | `panes_split_and_follow_the_active_tab`, `split_panes_show_their_notes`, `link_refactor_and_split_and_global_search_and_workspace_commands` |
| Canvas (`canvas.new`, a `.canvas` file opened) | drag the board to pan, scroll to zoom; drag a card to move it (a group takes its cards), its corner to resize, a side dot to another card for an arrow; double-click the board for a card, a text card to write (click away to keep), a note card to open it; Delete removes the selection (its arrows too); Mod+Z / Mod+Y; saved at once as JSON Canvas | `canvases_hold_cards_and_arrows`, `the_canvas_board_moves_connects_and_writes`, `json_canvas_round_trips_with_unknown_fields` |
| Inspect Agent Control (`tools.agentControl`) | a window: the channel agents reach the app on (control port and key file, or MCP), how many requests they made, the last ones with their errors | `agent_requests_are_logged` |
| Launch | the window opens as it was closed: maximized, or at its place and size (`window.json` in the user's cache folder) | `the_window_comes_back_where_it_was_and_hostile_files_are_ignored` |

## Known differences

Where Pyrite deliberately differs from Obsidian 1.8.10, and why.

- **A note is open in one tab at most.** Opening a note that another tab shows makes that tab
  active instead of showing the note twice. Each tab holds its own copy of the note, so two
  tabs on one file would overwrite each other's changes; Obsidian shares one buffer between
  them. Revisit when tabs share documents (splits).
- **Mermaid is Pyrite's own drawing, not Mermaid's.** Diagrams are parsed and laid out in Rust
  (layered layout for flowcharts) and coloured by the theme: the same graph may be placed
  differently than Mermaid.js places it, `classDef`/`style`/`click` are ignored, and the
  diagram types beyond flowchart, sequence and pie are not drawn yet.
- **Math is laid out by Pyrite, not MathJax.** `$…$` and `$$…$$` (one line, or a block of
  lines up to the line ending with `$$`) render a TeX subset — Greek, symbols, scripts,
  `\frac`, `\sqrt`, big operators with limits, `\left…\right`, font commands, accents,
  `matrix`/`pmatrix`/`bmatrix`/`cases`/`aligned`… — in STIX Two Math with simplified TeX
  metrics, so spacing differs slightly from Obsidian's MathJax. A command outside the subset
  shows as its source in the error colour (MathJax shows it in red too). Live Preview shows a
  block's source while the selection touches it (Obsidian also previews the formula under
  the source); a `$$` inside a quote or a list item stays text (#18).

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-11-03 | minor | The PDF set like a book: Libertinus, justified prose |
| 2026-11-03 | minor | Strict line breaks (Reading view, PDF) |
| 2026-11-03 | minor | Live Preview shows the syntax of the element the caret touches, not the line's |
| 2026-11-03 | minor | Shortcut hints in the status bar; Mod+Shift+G toggles the graph's scope |
| 2026-11-03 | minor | The formatting bar in the note's frame, above it by default |
| 2026-11-03 | minor | The vault picker completes typed paths (Tab, Enter) |
| 2026-11-03 | minor | Reading view doesn't edit the note from the window; New Note in a new tab, its title selected; `Mod+P` |
| 2026-10-23 | minor | Switching vaults closes the old vault's tabs |
| 2026-10-23 | minor | The title bar, the ribbon, the left panel's foot; canvas media |
| 2026-10-22 | minor | Math: a known difference |
| 2026-10-22 | minor | Mermaid diagrams (flowchart, sequence, pie) in Live Preview, Reading and PDF |
| 2026-10-22 | minor | The PDF prints code, callouts and footnotes in colour |
| 2026-10-22 | minor | Callouts fold on a click (view only); Reading view numbers and gathers footnotes |
| 2026-10-22 | minor | Markdown links are links, rewritten on rename and move |
| 2026-10-22 | minor | Search: regex, OR, groups, line/block/section/task, case and property operators |
| 2026-10-22 | minor | Footnotes: a known difference |
| 2026-10-21 | minor | PDF export, split panes, canvas, agent control |
| 2026-10-21 | minor | Search pane, fuzzy palette, heading and alias links, panels, embeds, attachments |
| 2026-10-21 | minor | Graph time-lapse |
| 2026-10-21 | minor | Full screen and Focus Mode; the window reopens as it was |
| 2026-10-21 | minor | Graph button (local graph of the open note), graph tabs, graph zoom, note context menus with icons, tabs reopened with the vault |
| 2026-10-21 | minor | Links follow renames and moves; location for new notes; templates; daily note on the local date; `[[` suggestions |
| 2026-10-20 | minor | Tabs: new, switch, close, reopen, open in a new tab; one tab per note |
| 2026-10-20 | minor | BUGS.md: word moves and deletes, paragraph moves (`Mod+Up` no longer folds), unresolved links create the note |
| 2026-10-20 | minor | G5.2: new note, delete to trash, clipboard, daily note |
| 2026-10-20 | minor | G4.6: appearance saved in the vault |
| 2026-10-20 | minor | G4.4: clicking a checkbox or a link; followLink uses the link at the position |
| 2026-10-20 | minor | G4.1: kinds follow the Markdown text; Enter continues lists and quotes; saving keeps every untouched byte |
| 2026-10-21 | minor | Panes: any number, a tab bar each; Open Link in Split opens a pane; a name refuses / \\ : * ? " < > \| |
| 2026-10-18 | minor | M3.2: navigation, search and refactor commands (extractSelection, openInSplit, search.global, revealInNavigation, showInSystemExplorer, workspace.commandPalette) |
| 2026-10-18 | minor | M3.1: search and quick switcher commands (find, replace, search tags, quick switcher) |
| 2026-10-18 | minor | M4.1: frontmatter properties commands (addProperty, editProperty, removeProperty, addTag) |
| 2026-10-18 | minor | M2.5: link creation commands (insert Markdown link, insert embed transclusion) |
| 2026-10-18 | minor | M2.4: section folding commands (toggle fold, fold all, unfold all) |
| 2026-10-18 | minor | M2.2: block and list formatting (blockquote, code block, bullet list, numbered list, task list, toggle task) |
| 2026-10-18 | minor | M2.1: inline formatting follows Obsidian (Markdown markers around the selection); heading applies to every touched paragraph |
| 2026-10-17 | major | First version |
