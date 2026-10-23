# Performance

> **Last reviewed:** 2026-10-23 · **Last updated:** 2026-10-23 · **Change:** major (first version: benchmarks, the review's results) · **Target:** Obsidian 1.8.10

How fast Pyrite is on colossal data, how that is measured, and what to optimize next. From the
code review of 2026-10-23 ([refactoring.md](refactoring.md), R5).

## How it is measured

`cargo xtask bench [FILTER]` runs the benchmarks in release and prints one table; a median over
its budget is marked `OVER`. It is not a CI gate: timings depend on the machine. Run it before
and after any change to a hot path, and update the tables below when they move.

- **The data** is generated (`engine::synthetic`), deterministic and our own text: a vault of
  20,000 notes of 60 lines with 10 links each (200,000 links, 79 MB), a note of 200,000 lines
  (11 MB), a canvas of 10,000 cards and 5,000 arrows, 100 tabs (the cap). The notes mix every
  kind of line (frontmatter, headings, lists, tasks, callouts, code, tables, math, links, tags)
  so that the renderer and the indexer do their real work. The fixtures are written once under
  the system's temporary folder (`pyrite-bench/`) and kept; a benchmark that saves into one
  spoils it, and the next run makes it again.
- **The engine's benchmarks** (`engine/src/bench.rs`) time commands through `Session::run`, as
  the window, the CLI and agents run them.
- **The window's benchmarks** (`ui/src/bench.rs`) time a frame: `App::logic` and `App::ui` in
  `egui::Context::run_ui`, then the tessellation. Only the GPU's part is left out.
- **The budgets**: a frame 16 ms (60 per second); a keystroke a few ms; a search 200 ms; opening
  a vault 2 s. `PYRITE_BENCH_SCALE=0.1` runs everything ten times smaller (quick check), `=5`
  looks for the next wall.

Results below: AMD Ryzen 9 9900X (12 cores), 62 GB, Linux, release build, scale 1.

## The window: a frame

| Frame | Before the review | Now |
|---|---|---|
| Note of 200,000 lines: first frames (opening it) | 4,700–7,100 ms | 48 ms |
| Note of 200,000 lines: idle, scrolling | 70–93 ms | 6–7 ms |
| Note of 200,000 lines: typing in a paragraph | 74–96 ms | 10–11 ms |
| Note of 200,000 lines: Enter in a paragraph | 74–96 ms | 12–13 ms |
| Vault of 20,000 notes, file explorer shown, idle | 73 ms | 0.35 ms |
| 100 tabs, idle | 73 ms | 0.5 ms |
| Search pane: a keystroke in its query | 264 ms | 1.5 ms (searches once typing pauses, 0.25 s) |
| Search pane: the search itself | 91 ms | 24 ms |
| Quick Switcher: opening it (every note listed) | 95 ms | 10 ms |
| Graph of 20,000 notes and 170,000 links, settling | 100 ms | 13 ms |
| Canvas of 10,000 cards, idle or scrolling | 81–85 ms | 12 ms |

## The engine: a command

| Command | Before | Now |
|---|---|---|
| `vault.open` (20,000 notes) | 470 ms | 500 ms |
| `search.global`, a common word (first 200 notes found) | 88 ms | 7 ms |
| `search.global`, no match (every note read) | not measured | 27 ms |
| `nav.quickSwitcher`, a keystroke | 22 ms | 5.5 ms |
| `link.mentions` with unlinked mentions (every note read) | 790 ms | 95 ms |
| graph tick (the simulation's step, once per frame) | 16.4 ms | 6.9 ms |
| `graph.data` (300 ticks of layout, then JSON) | 5,000 ms | 2,060 ms |
| `text.insert` in a note of 200,000 lines | 2.8 ms | 3.0 ms |
| `edit.undo` in a note of 200,000 lines | 5.4 ms | 5.7 ms |
| `find.replace` all, 200,000 lines | 12 ms | 12 ms |
| `file.save`, 200,000 lines, atomic | 9.5 ms | 8.6 ms |
| `file.exportPdf`, 10,000 lines | 167 ms | 177 ms |
| `canvas.moveCard`, 10,000 cards (saved) | 5.3 ms | 5.3 ms |

## What was found and fixed

1. **The file explorer read the whole vault from disk at every frame, forever.** `vault.tree`
   was flagged as changing files (R2 gave the flag to every `file.*` and `vault.*` command,
   read-only ones included); the explorer reads the tree again when files change: each read
   asked for the next. 40 ms a frame on 20,000 notes, the processor and the disk never idle. The
   title bar's vault list did the same with `vault.recent`. Read-only commands carry no flag
   now (`command_traits_are_flags_matching_their_areas` lists them;
   `idle_frames_read_nothing_again` in the window's tests).
2. **The editor laid out and placed every line at every frame.** It now keeps the note's
   structure (`editor/structure.rs`: what each line is, made again only when the note changes,
   and not even then when plain lines were edited, added or removed) and a height map
   (`editor/heights.rs`: each line's measured or estimated height, kept through edits). A frame
   lays out the lines in view and those around the caret, nothing else.
3. **The file explorer and the palette drew every row**: they draw the rows in view now.
4. **The canvas looked up each arrow's two cards in the list of cards**, and copied the
   board, at every frame: an index by id, built once a frame, and no copy.
5. **The graph drew 170,000 lines as 170,000 shapes**: one mesh now (`LineBatch`).
6. **The search pane searched at every keystroke**, and when the open note changed: it waits
   for typing to pause.
7. **`search.global`, `nav.quickSwitcher` and `link.mentions` walked the disk** for the list of
   notes, and the search built a map of every tag of the vault at every call: the index knows
   both. Reading the notes is shared out between the cores (`engine::parallel`), in batches,
   the results in the vault's order (the same answer on one core and on sixteen).
8. **The graph's repulsion** allocated a stack per dot and ran on one core: one stack per
   thread, the dots shared out between the cores (bit-identical results).

## What to optimize next

Ranked by what a person would feel first.

1. **`graph.data` and `graph.exportSvg` lay the graph out for 300 ticks** before answering:
   2 s on 20,000 notes. An agent asking for the data waits. Options: answer the positions of
   the window's layout when one is open; fewer ticks for big graphs (the picture is already
   readable after ~100); a coarser repulsion (θ) while hot.
2. **The first frame of the graph** (144 ms) builds the data and the first layout on the UI
   thread; the canvas frame (12 ms) paints each visible card's Markdown again at every frame
   (no layout cache per card, as the editor has).
3. **Every command on a note of 200,000 lines costs 3–6 ms** (`Session::run` copies the tab
   for the rollback, `reclassify` reads every line, the undo snapshot): fine today, linear
   all the same. `reclassify` could start at the first changed block and stop once the kinds
   agree again.
4. **Typing in a callout, a table, a code block or a `$$` block of a note of 200,000 lines**
   makes the structure again (10 ms a keystroke): following those edits too (the structure
   around the edited line only) would bring them to the cost of a paragraph.
5. **`vault.open` (0.5 s) and `vault.refresh` (52 ms) read the files one by one** on one core:
   `engine::parallel` would divide them. `vault.refresh` runs each time the window gets the
   focus back.
6. **`link.mentions` still reads every note** (95 ms on 20,000): a word index (name → notes),
   kept with the link index, would answer without reading.
7. **Memory** is not measured yet (the editor keeps the layouts of the lines laid out, the
   index every note's links and tags). A benchmark should report the process's peak.

Not measured yet: PDF export of a note longer than 2,000 pages (refused by design:
`MAX_PAGES`), embeds and Mermaid diagrams in bulk, a theme with thousands of rules.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-23 | major | First version: `cargo xtask bench`, the fixtures, results before and after the review's fixes, what to optimize next |
