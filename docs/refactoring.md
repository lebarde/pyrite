# Refactoring plan

> **Last reviewed:** 2026-10-23 · **Last updated:** 2026-12-22 · **Change:** R9 (tests by theme, the editor by job, no function over 100 lines but the tables) · **Target:** Obsidian 1.8.10

The code's structural debts and the plan to pay them, from the review of 2026-10-21 (catalog at
100 %, about 28.7k lines of Rust, 249 tests). The owner agreed with the plan. Each item is a gap
of [`gaps.md`](gaps.md) (#17), ranked by how much later work it blocks.

## Verdict

**No spaghetti, no rewrite.** The foundations hold:

- Layers are enforced by `cargo xtask layers`.
- The panic lints are on in every production crate.
- Every user action is a command run through `Session::run`.
- The model is "one block = one source line".
- The engine runs without the UI.
- The registry is covered by structural tests.

The debts are local. One of them (R1) grows with every new kind of tab, so it comes first.

## R1 — Tabs as values, not swapped fields

**Done (2026-10-21).** First half: a tab is one value, `tabs::Tab` (note, selection, file,
undo, redo, graph view, canvas); the active one is `Session::tab` (`s.tab.doc`…), the others
wait whole in `Tabs` and change places with it. `TabInfo` comes from one function, and
`Rollback` puts back the whole tab and the layout, so a failed graph or canvas command leaves
nothing half changed (`every_example_runs_on_graph_and_canvas_tabs`). Second half (R1b): the
panes are a tree, `panes::Layout` (`PaneNode::Pane` with its tab ids and the one it shows,
`PaneNode::Split` with its direction and children; same-direction splits kept flat, at most
16 panes); it orders the tabs, so `Split`, `follow_split` and the UI's second editor are gone.
Each pane has its tab bar; the window draws the tree recursively, one editor per pane without
the focus (`panes_split_flat_and_collapse`, `panes_split_and_follow_the_active_tab`,
`split_panes_show_their_notes`). The tabs stay one list with the active one in `Session::tab`
rather than a `TabContent` enum: commands keep `s.tab` and nothing else had to change. What
follows is the plan as written.

**Priority: before more panes (gap #9) and before extensions (gap #14). ~8 h.**

The active tab lives in `Session`'s own fields: `doc`, `sel`, `path`, `dirty`, `history`,
`redo`, `typing_open`, `graph_view`, `canvas`. The other tabs are copies of the same fields in
`tabs::Parked`, swapped in when they become active. `Session` has about thirty fields that mix
the active note with window-wide state: vault, index, appearance, options, workspace, agents,
recording.

The costs:

- **Every kind of tab touches five places.** The graph view and canvas each had to be added to
  `Session`, `Parked`, `TabInfo`, `title_of` and `follow_split`. A PDF, settings or web tab would
  repeat this.
- **Failures are only partly rolled back.** `Session::run`'s `Rollback` puts back the note, the
  selection, the undo stacks and the dirty flag, but not `graph_view`, `canvas` or `workspace`.
  A failed graph or canvas command can leave them half changed.
- **Two panes are a special case.** `Split` holds two tab ids, and the UI keeps a second
  `Editor` (`editor2`). Going beyond two panes, or giving each pane its own tab bar, means more
  special cases.

The target:

```rust
pub struct Tab { id: u64, content: TabContent }
pub enum TabContent {
    Empty,
    Note(NoteState),        // doc, sel, path, dirty, history, redo, typing_open
    Graph(GraphView),
    Canvas(CanvasView),
}
pub struct Session { tabs: Vec<Tab>, active: usize, layout: PaneLayout, /* window-wide state */ }
```

- Commands reach the active note through `s.note()` / `s.note_mut()`, which return an error
  when the active tab shows no note. They no longer read `s.doc` directly.
- `PaneLayout` is a tree of panes, each with its own tab list. The window draws it recursively.
- `Rollback` snapshots the active `Tab` whole, plus the workspace.

**How:** one mechanical commit that adds the accessors and moves every command to them, with
behaviour unchanged and all tests green. Then a second commit that replaces the swap.
The behaviour tests (`tests_behavior/`) and the UI tests are the safety net. Add one test that runs every command
example while a graph tab and a canvas tab are open.

## R2 — Command traits as flags, not id prefixes

**Done (2026-10-21):** `touches_files`, `moves_caret`, `recordable`, `joins_typing` on
`CommandSpec` (`.files()`, `.caret()`, `.unrecorded()`, `.typing()`), listed by `commands`;
`command_traits_are_flags_matching_their_areas` pins the built-in ones. What follows is the
plan as written.

`Session::run` decides behaviour from the command id's text:

- `id.starts_with("file.") || id.starts_with("vault.")` bumps `files_version`;
- `"caret."` and `"select."` close the typing step and are recorded in macros;
- `"tools."` is never recorded;
- `id == "text.insert"` joins typing into one undo step.

The UI does the same (`id.starts_with("text.")` for autosave, `"caret."` for shortcuts). An
extension's command could never get these behaviours, and renaming an area would silently change
them. These traits should be fields on `CommandSpec`, set by builder methods next to `.pure()` (now `.keeps_document()`)
and `.loads()`: `touches_files`, `moves_caret`, `recordable`, `joins_typing`. A test should check
that the built-in commands keep the traits they have today.

## R3 — Typed command parameters

**Done (2026-10-22).** Every command's parameters are a struct declared with `params!`
(`crates/engine/src/params.rs`): serde deserializes it (names in camelCase,
`deny_unknown_fields`), and the same field list gives its description (`Shape`: each field's
name, JSON Schema, required or not, default, doc comment). No new dependency: the schema comes
from a small `Schema` trait on the field types (`String`, numbers, `bool`, `Option`, `Vec`,
`Pos`, `FilePath` with `format: "path"`, enums from `choice!`, a few hand-written ones like the
heading level). `CommandSpec::new` takes a typed `run` (`fn(&mut Session, P)`); the JSON is
parsed into `P` before it runs, and a bad parameter is refused with a message that names it
(`unknown parameter `txt`; accepted: `text``, `` `limit`: invalid type… ``,
`` `to` (path) is required ``). `CommandSpec::raw` remains for commands described at run time
(tests, later extensions). The `params` summary is written from the shape, with the command's
`note`. The schema feeds:

- `commands` and `engine.commands` (`schema` beside `params`); `pyrite-cli commands [ID|AREA]
  [--summary | --json]` (one command a line by default: id, label, shortcut);
- MCP: one `execute` tool whose `command` is an enum of the ids, and `list_commands` with
  `command` / `area` filters answering each schema (not one tool per command: about 200 tools
  exceed what clients list and cost every turn; not a `oneOf`: clients handle it unevenly);
- the palette's form (`crates/ui/src/params.rs`): text, path, whole number, number, box,
  choices, JSON for the rest; required fields; defaults as hints;
- `hostile_params_per_schema_never_panic`: every field of every command gets every kind of
  junk, each required field is left out, an unknown field must be refused by name. It found a
  real bug at once: `find.replace` with a line break in the replacement put it inside a block.

Behaviour change: a parameter of the wrong type used to be ignored (`p::bool` gave `None`); it
is an error now (`canvases_hold_cards_and_arrows` pins it).

What it was:

Each command describes its parameters in a free-text string (`params`). It reads them one by one
with `p::str`, `p::req_str` and the like (about 150 calls). MCP therefore exposes a single
generic `execute` tool whose `params` is any object. The costs:

- Agents learn the shapes from prose.
- Nothing checks that the prose matches the code.
- Extensions would have to repeat the pattern.

Target: one `#[derive(Deserialize)]` struct per command, with its JSON Schema generated from the
struct. Ideally the schema is written by hand from the struct in a small derive-free helper, so
no new dependency is needed; adding one goes through the owner's dependency rule. The schema
feeds:

- `commands` (the CLI listing);
- MCP (one tool per area, or `execute` with a `oneOf`);
- the palette's parameter form;
- the hostile-params test.

Unknown fields become an error. Migrate area by area; the `params` string stays as the human
summary.

## R4 — Split the long files and functions

**Files split on 2026-10-23; the long functions continue as [R7](#r7--long-functions-and-crate-boundaries).**

The longest files were cut along the jobs (often the sections) they already had, code moved as
is, the same functions and tests before and after, one commit each:

| Was | Now |
|---|---|
| `ui/src/lib.rs` (3,598 lines) | `lib.rs` (`App`, its frame loop, `run`), `palette.rs`, `dialogs.rs`, `panes.rs`, `keys.rs`, `tests.rs` |
| `render/src/math.rs` (2,757) | `math/`: `mod.rs` (API, `$$` blocks), `node.rs`, `symbols.rs`, `parse.rs`, `layout.rs`, `linear.rs`, `tests.rs` |
| `engine/src/tests_behavior.rs` (2,033) | `tests_behavior/`: `editing`, `links`, `vault`, `views`, `workspace` |
| `ui/src/editor.rs` (1,600) | `editor/`: `mod.rs` (`Editor`, `show_view`), `layout.rs`, `paint.rs`, `hit.rs` |
| `engine/src/pdf.rs` (1,440) | `pdf/`: `mod.rs` (`export`), `theme.rs`, `fonts.rs`, `layout.rs`, `draw.rs`, `pictures.rs`, `tests.rs` |
| `engine/src/graph_view.rs` (1,217) | `graph_view/`: `mod.rs` (data), `timelapse.rs`, `forces.rs`, `svg.rs`, `tests.rs` |
| `render/src/code.rs` (1,087) | `code/`: `mod.rs` (the highlighter), `languages.rs` (the data), `tests.rs` |

In a folder module, an item is `pub(super)` only when a sibling uses it, and the public items
keep their paths (re-exported).

The long functions:

The egui front end has a few functions that are long because immediate-mode code reads top to
bottom:

| Function | Lines |
|---|---|
| `ui::canvas::CanvasPane::show` | ~290 |
| `ui::App::palette_list` | ~260 |
| `ui::editor::Editor::show_view` | ~215 |
| `ui::App::ui` | ~200 |
| `ui::graph::GraphPane::show` | ~170 |

Two of them grew since: `ui::editor::Editor::show_view` is now about 420 lines and
`engine::pdf::export` about 510. Rules:

- Cut each long function into input / layout / paint steps.
- Keep `App` as the dispatcher.

Another engine function is long too, measured, not urgent: `engine::icons::for_command` (a 140-line table that could become data).

## The review of 2026-10-23

The owner asked for a review of the whole code: technical
debt, refactorings, the ratio of comments to code, performance on colossal data, and the
general level, toward code that anyone discovering it can understand. Measured that day:
about 34,100 lines of production code (tests left out), 379 tests, 9.5 % of the production
lines are comments (`cargo xtask stats --comments`: `render` and `style` 7 %, `render::math`
and `render::mermaid::sequence` 2–4 %). The verdict of 2026-10-21 holds: no spaghetti, the
foundations are sound, the debts are local. The plan, in order:

1. **Measure** (done): `cargo xtask bench` (colossal fixtures, the engine's commands and the
   window's frames), `cargo xtask stats --comments --functions`.
2. **Performance** (done): R5.
3. **Quick wins** (done): R6.
4. **Long functions and crate boundaries** (under way): R7 (R4's second half).
5. **Transmission**: R8, later, with the owner.

## R5 — Performance on colossal data

**Done (2026-10-23).** Measured with a vault of 20,000 notes and 200,000 links, a note of
200,000 lines, a canvas of 10,000 cards, 100 tabs; every frame of the window was 70–100 ms
(budget: 16), and the editor took 5–7 s to open the big note. All frames are within budget
now; the results, what was fixed and what to optimize next are in
[performance.md](performance.md). The fixes:

- **A bug**: read-only `vault.*` and `file.*` commands were flagged as changing files (R2), so
  the file explorer read the whole vault from disk at every frame, forever.
- **The editor is virtualized**: `editor::structure` (what each line is, kept while the note
  doesn't change, followed through plain edits) and `editor::heights` (each line's measured or
  estimated height, kept through edits); a frame lays out only the lines in view and around
  the caret. What each line is now lives apart from `show_view`, which still places, paints
  and answers the mouse in one function (R7 cuts it).
- The file explorer and the palette draw only the rows in view; the canvas indexes its cards
  once a frame; the graph's links are one mesh; the search pane waits for typing to pause.
- `engine::parallel` shares a job out between the cores, results in order: `search.global`,
  unlinked mentions and the graph's repulsion use it. The notes and tags come from the index,
  never from a walk of the disk.

## R6 — Quick wins from the review

**Done (2026-10-23).**

- **Lints in one place.** The "never crash" denials (`unwrap_used`, `expect_used`, `panic`,
  `unimplemented`, `todo`, `unreachable`, `indexing_slicing`) were repeated in 33 files; they
  are in `[workspace.lints.clippy]` now, every crate takes them with `[lints] workspace = true`
  and `cargo xtask layers` checks it. The tooling (`xtask`) is held to them too.
- **Code fences paired in one place.** `model::line::fences` (and `Document::fences`) pairs
  each opening fence with the line that closes it; `Document::reclassify`, the highlighter
  (`render::code::lines`), the Mermaid fences and the editor's Reading view use it (four
  copies of the same loop before).
- **`.pure()` is `.keeps_document()`**, and says what it guarantees: no undo step, no dirty
  flag, no rollback; such a command checks what can fail first and changes things last
  (`Session::run` puts back only the active tab and the layout, for commands that change the
  document).
- **`find.find` without case gave wrong offsets** after a character whose lowercase is longer
  (`İİİ abc`: `abc` at 10 instead of 7): it compares the characters lowercased one by one on
  the line itself now (`find_without_case_reports_offsets_in_the_line`).

What remains of the rollback question, for later: a command that keeps the document has no
rollback at all, by design (a copy of the tab on every caret move would cost 1 ms on a note
of 200,000 lines). The convention (check first, change last) is written, not enforced.

## R7 — Long functions and crate boundaries

**Under way** (R4's second half). Done on 2026-10-23, behaviour unchanged and outputs compared
before and after (PDFs to the byte, diagram geometry, highlighter tokens): `engine::pdf::export`
(509 lines → `paragraphs`, `Pager`, `number`, `objects`, `file`), `ui::editor::Editor::show_view`
(415 → `structure_of`, `measure`, `runs`, `place`, `place_line`, `paint`, `caret`, `mouse`),
`render::mermaid::layered::layout` (397 → its six steps), `render::mermaid::sequence::layout`
(320 → `columns`, `Board`), `render::code::highlight` (233 → `Scan` and its rules),
`ui::canvas::CanvasPane::show` (297 → `point`, `mouse`, `drag`, `arrow_at`, `paint_arrows`,
`paint_handles`, `write_in_card`; the cards found through the frame's index, never the list).

Done on 2026-11-06, the tests untouched: `ui::App::ui` (244 → `ui::frame`, a page that is the frame's list of steps), `ui::palette::App::palette_list` (277 → its rows' sources, the keys, the window, a row, the choice), `render::inline::parse_into` (179 → `Scan`, one reader per syntax), `render::math::parse::Parser::command` (186 → what prints nothing, `symbol_named`, `construct`), `ui::graph::GraphPane::show_graph` (179 → `advance`, `film_frame`, `film_controls`).

Done on 2026-11-06 too, the tests untouched: `ui::editor::layout::layout_block` (203 → `Run`, the text as it is laid out; `place_formulas`, `cell_boxes`), `ui::dialogs::App::picker` (186 → `picker_answer`, `picker_dialog_answer`, `recent_vaults`, `folder_field`, `folder_list`, `picker_buttons`), `apps::pyrite::main` (160 → `remembered_session`, `open_as_asked`, `viewport`), `style::parse::selector_at_depth` (153 → `Reading`, one reader per syntax), `ui::graph::GraphPane::paint` (149 → `Scene`, `paint_lines`, `paint_dots`, `label_alpha`, `paint_labels`).

Done on 2026-12-12, the tests untouched (and new ones where a function had none: a base's dialogs, the editor's menu): thirteen functions that had grown back above 150 lines since: `ui::bases::BasePane::dialogs` (232 → a struct per dialog with its `show`), `engine::keymap::vim::run` (222 → `move_by`, `operate_on`, `toggle_visual`, `toggle_case`, `join`, `undo_or_redo`), `ui::settings::setting` (181 → `Setting`, a method per control), `ui::map::MapView::show` (177 → `steer`, `paint_land`, `paint_pins`, `paint_places`), `ui::editor::Editor::mouse` (175 → `Under`, `pressed_on`, `context`), `ui::panels::SearchPane::show` (172), `ui::keys::App::key` (171 → `base_key`, `media_key`, `canvas_key`, `note_key`, `shortcut`), `ui::menu::editor` (162 → lists of rows), `engine::Session::run` (160 → `before`, `cursors_for`, `call`, `succeeded`, `mark_changed`, `failed`), `ui::bases::BasePane::row_line` (157 → `edit_in_cell`, `paint_check`, `paint_cell_text`, `cell_menu`), `ui::editor::Editor::show_view` (154), `ui::shell::FileTree::show` (151 → `header`, `rows`). Two bugs found on the way, fixed apart: the keyboard's context menu lost its submenus' clicks, and eight texts of the panels were in no catalog.

On 2026-12-14, `ui::editor::Editor::show_view` had passed 150 lines again with the fold arrows (152): back to 135 (`paint_marked`, `handles`), the tests untouched. Two of the 100-to-150 cut as the night's work went through them: `engine::keymap::vim::run` (146 → 116: `select_object`, `set_mark`, `scroll_half`, `replace_mode`, `other_column`, `reselect`) and `ui::media::MediaPane::pages_view` (129 → under 100: `rasterize`, `paint_over`, `PageLooks`).

**Next:** no function outside the tables is above 150 lines (checked again on 2026-12-12; the tables: `icons::for_command`, `settings::describe`, the `specs` lists, `style::props::apply`). `engine::icons::for_command` (213) stays: it is a table already, and a `match` reads better than a list of pairs. The 32 functions of 100 to 150 lines are cut when work takes us through them (`cargo xtask stats --functions`), then the crate boundaries below, with outputs compared before and after as above (a probe test writing the output to a file, run on both
versions).

The list as measured before the work started:

| Function | Lines |
|---|---|
| `engine::pdf::export` | 509 |
| `ui::editor::Editor::show_view` | 415 |
| `render::mermaid::layered::layout` | 397 |
| `render::mermaid::sequence::layout` | 320 |
| `ui::canvas::CanvasPane::show` | 291 |
| `ui::palette::App::palette_list` | 262 |
| `render::code::highlight` | 233 |
| `ui::App::ui` | 222 |
| `render::math::parse::Parser::command` | 186 |
| `render::inline::parse_into` | 179 |
| `engine::icons::for_command` | 170 (a table: data) |

Cut each along its steps (input / layout / paint for the window; measure / break / place /
draw for the PDF and the diagrams), behaviour unchanged, one commit each.

The crate boundaries: `engine` (14,000 lines) holds the session and the commands, and also
the PDF writer (`engine::pdf`, its own typesetting) and the graph's layout
(`engine::graph_view`); `render` holds the TeX layout (`render::math`) and the diagrams
(`render::mermaid`). Each is a subject of its own with its own vocabulary: as crates
(`pyrite-pdf`, `pyrite-graph`, `pyrite-math`, `pyrite-mermaid`) they would be read alone,
compiled in parallel, and their layers checked by `cargo xtask layers`.

Done on 2026-12-12 for the two that needed nothing else: `pyrite-math` (`render::math`, 2,984 lines) and `pyrite-mermaid` (`render::mermaid`, 7,903 lines), on layer 2 (they read `model` only), re-exported by `render` as `math` and `mermaid`, so no caller changed; their 66 tests moved with them. `engine::pdf` and `engine::graph_view` stay: the PDF writer reads the appearance, the attachments, the icons, the diagrams and remote pictures; the graph's layout the clock, the excluded files and the link graph. As crates they would need those handed in (a trait or plain data): a change of design to agree on first.

## R8 — Transmission

**Specified by the owner and begun again on 2026-12-22**: the visits of the code, a vault ([`docs/code`](code/Start%20here.md)), for people to walk through it: an overall plan, guided visits, a notebook of the Rust and egui notions Pyrite uses, every page in English and in French, all checked against the code by `cargo xtask docs`. The owner approved the tone on the first visit (2026-12-24). Written: the plan; five visits (a click, a letter down to the disk, opening a vault, a line of Markdown to the pixels, an agent's request); eight notions. To come: the why beside the code. **Before, from 2026-11-06, the owner agreeing.** Done: a narrative `//!` on `engine`, `model`, `formats`, `agent`, `ui`, `render`, `style` and `render::mermaid` (what it is for, where to start reading, its invariants with the test guarding each, why it is built so); a key press followed from the window to the disk (now a visit); `cargo doc` with no broken link is part of `cargo xtask ci`. `render::math` explains TeX's model where it is used. Left: `style`, `render::mermaid`, `missing_docs`. The goal: every module, every choice and every invariant understood

`missing_docs` is on, as a warning the gate refuses, for `geom`, `i18n`, `model`, `style`, `render::math` and `render::mermaid`.
by someone who discovers the code. Not more comments for their own sake, but three layers that
are missing: a narrative `//!` per crate (its job, its central types, how data flows through
it, its invariants, where to start reading: `cargo doc` becomes the book of the project); the
invariants next to the code they constrain, each naming the test that guards it; the reasons
for the choices (blocks shared by `Arc` rather than a rope, an immediate-mode UI, one MCP
`execute` tool, the caps on tabs and panes) written where they can be found. `missing_docs`
turned on crate by crate, the algorithmic code first (`render::math`, `render::mermaid`,
`style`), from the bottom layer up.

## R9 — The owner's review of 2026-12-22: reliable first, then easy to visit

**Done (2026-12-22)**, one commit each, behaviour unchanged and proved so (below). The owner asked for a more reliable product and for code people can visit; the bugs came first (see `CHANGELOG.md`), then this, then the documentation (R8 goes on from here).

- **The window's tests by theme.** `ui/src/tests.rs` (9,118 lines, in the order they were written) is `ui/src/tests/`, one file per theme (`editor`, `links`, `files`, `narrow`…); `mod.rs` holds what several share.
- **The editor by job.** `ui/src/editor/mod.rs` (1,890 lines) and `layout.rs` (1,418) are fifteen files: `structure` (what each line is), `place` (where the lines go), `pieces` then `run` (a line styled, then laid out), `paint`, `caret`, `pointer`, `handles`, `around` (the title, the properties, the backlinks at the foot)… The parameters that always went together are values: `Note`, `Showing`, `Room`.
- **No function over 100 lines but the tables.** The 40 that were, 100 to 145 lines, are cut by step. `clippy::too_many_lines` keeps it so (in `Cargo.toml`): the 15 left are tables, and say so where the lint is allowed.
- **What was written twice, once**: the tab a view opens in (`workspace::tab_for_view`, three copies), the links rewritten in a note, a diagram's lines, the graph's classes, a phone's first vault, what is turned in a right-to-left window (`mirror::turned`, `mirror::ends`)…

**How a refactoring is proved to change nothing.** Two tools, ignored tests that write files to compare before and after; how to run each is at the top of its file:

- `ui/src/tests/prints.rs`: every shape painted in 469 scenes (a note with everything in the three views, the caret on each of its lines, panels, menus, drags, settings, a PDF, the chat; a desktop's window, a narrow one, a phone's; English and Arabic).
- `engine/src/answers.rs`: what the readers, the session and the exports answer to 50,000 inputs, the fuzzing corpora ([`fuzzing.md`](fuzzing.md)): formulas, diagrams, PDFs to the byte, bases, searches, Vim's keys.

They found bugs too, by showing what was never the same twice or what should not have been: a window that never rested in Arabic, a base's errors changing order, previews showing raw Markdown in Source mode, a command's form out of place in a right-to-left window. Each was fixed in a commit of its own, with its test.

## Not debts

- **The vault index's quadratic open** was a bug, not a refactor; fixed locally in
  `engine::graph` (S1, 2026-10-21).
- **Static `fn` pointers in the registry** are known and planned in
  [extensions.md](extensions.md). R2 and R3 prepare the ground.
