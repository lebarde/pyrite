# Refactoring plan

> **Last reviewed:** 2026-10-21 · **Last updated:** 2026-10-21 · **Change:** minor (R1 done: the pane tree) · **Target:** Obsidian 1.8.10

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
`tests_behavior.rs` and the UI tests are the safety net. Add one test that runs every command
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
them. These traits should be fields on `CommandSpec`, set by builder methods next to `.pure()`
and `.loads()`: `touches_files`, `moves_caret`, `recordable`, `joins_typing`. A test should check
that the built-in commands keep the traits they have today.

## R3 — Typed command parameters

**~10 h; before the extension prototype X0.**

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

## R4 — Split the long UI functions

**Ongoing, with the tickets that touch them; not a project of its own.**

The egui front end has a few functions that are long because immediate-mode code reads top to
bottom:

| Function | Lines |
|---|---|
| `ui::canvas::CanvasPane::show` | ~290 |
| `ui::App::palette_list` | ~260 |
| `ui::editor::Editor::show_view` | ~215 |
| `ui::App::ui` | ~200 |
| `ui::graph::GraphPane::show` | ~170 |

`crates/ui/src/lib.rs` (about 1,460 lines without its tests) holds the app, the palette, the
keyboard and the dialogs. Rules:

- When a ticket touches one of these, move the palette into `ui/palette.rs` and the keyboard
  into `ui/keys.rs`.
- Cut each long function into input / layout / paint steps.
- Keep `App` as the dispatcher.

Two other engine functions are long too. They are measured, not urgent: `engine::pdf::export`
(~260 lines) and `engine::icons::for_command` (a 140-line table that could become data).

## Not debts

- **The vault index's quadratic open** was a bug, not a refactor; fixed locally in
  `engine::graph` (S1, 2026-10-21).
- **Static `fn` pointers in the registry** are known and planned in
  [extensions.md](extensions.md). R2 and R3 prepare the ground.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-21 | minor | R1 done: panes as a tree, a tab bar per pane |
| 2026-10-21 | minor | R1 first half: tabs as values, whole-tab rollback |
| 2026-10-21 | minor | R2 done; the quadratic index fixed |
| 2026-10-21 | major | First version: review after catalog parity 100 %; R1–R4 |
