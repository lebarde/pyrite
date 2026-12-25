# Performance

> **Last reviewed:** 2026-11-10 · **Last updated:** 2026-12-25 · **Change:** minor (the graph and the map, twice as fast) · **Target:** Obsidian 1.8.10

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

Results below: AMD Ryzen 9 9900X (12 cores), 62 GB, Linux, release build, scale 1. In the
second pass (2026-11-10) the numbers varied from one run to the next, most of all those that
write to the disk (`file.save`, the canvas's commands, which save): where a number moved
little, both versions were run side by side (`git worktree` of the version before) rather
than compared with the first pass's table. (The load average then read about 5: the
benchmarks' own threads and the builds between them, nothing else running.)

**Profiling.** `perf` (`nix shell nixpkgs#perf`) on the benchmark binaries, built in their
own folder with symbols and frame pointers:
`RUSTFLAGS="-C force-frame-pointers=yes" CARGO_TARGET_DIR=target/prof
CARGO_PROFILE_RELEASE_DEBUG=line-tables-only cargo test --release -p pyrite-ui --lib --no-run`,
then `perf record -g` on one benchmark (`--ignored --exact bench::…`) and `perf report
--children` for who calls what.

## The window: a frame

| Frame | Before the review | 2026-10-23 | 2026-11-10 |
|---|---|---|---|
| Note of 200,000 lines: first frames (opening it) | 4,700–7,100 ms | 48 ms | 40 ms |
| Note of 200,000 lines: idle, scrolling | 70–93 ms | 6–8 ms | 0.4–0.5 ms |
| Note of 200,000 lines: typing in a paragraph | 74–96 ms | 10–15 ms | 3.7–4 ms |
| Note of 200,000 lines: Enter in a paragraph | 74–96 ms | 12–18 ms | 3.6 ms |
| Vault of 20,000 notes, file explorer shown, idle | 73 ms | 0.35 ms | 0.45 ms |
| 100 tabs, idle | 73 ms | 0.5 ms | 0.5 ms |
| Tags pane: its first frame | — | 45 ms | 1.1 ms |
| Search pane: idle, or a keystroke in its query | 264 ms | 10.5 ms | 0.6 ms |
| Search pane: the search itself | 91 ms | 24–41 ms | 10 ms |
| Quick Switcher: opening it (every note listed) | 95 ms | 10 ms | 7 ms |
| Graph of 20,000 notes and 170,000 links, settling | 100 ms | 13 ms | 15–16 ms (the version before, run alongside: 15–17); 2026-12-25: 11.4 ms |
| Canvas of 10,000 cards, idle or scrolling | 81–85 ms | 12 ms | 5.5 ms |

The left panel sliding open or closed (2026-12-11) narrows the note at each frame: 0.5 ms a frame on the note of 200,000 lines in readable lines (its rows don't change), 6 ms when its lines are as wide as the pane (those in view are laid out again).

The panels of December (2026-12-12; `bench_frames_chat`, `bench_frames_panels_and_themes`,
`bench_frames_terminal`), the
note of 200,000 lines behind them in Live Preview:

| Frame | 2026-12-12 |
|---|---|
| Chat, 60 turns of some 1,600 characters: idle, scrolling | 0.11 ms |
| Chat, 60 turns: an answer growing a word a frame | 0.4 ms |
| Commands at the right (every command listed): opening them, a keystroke, idle | 0.8, 0.7, 0.6 ms |
| Settings: idle, or a section's first frame | 3.2 ms → 0.8 ms |
| Settings › Hotkeys, idle (some 500 commands; on an empty window) | 2.7 ms → 0.4 ms |
| Theme changed (light or dark, a built-in theme): the frame after | 6.4 ms (the lines in view laid out again) |
| A built-in theme, scrolling | 0.6 ms |
| Graph of 20,000 notes and 170,000 links, zooming out (all in view) | 16.1 ms → 14.8 ms; 2026-12-25: 11.8 ms |
| File explorer, 20,000 notes: the frame after a note is saved (autosave while typing) | some 24 ms → 7.2 ms |
| Phone in portrait (412 × 915 points, `bench_frames_phone`): a note idle, scrolling, typing | 0.1 ms |
| Phone: the files' drawer (20,000 notes), idle or scrolling | 0.4 ms |
| Phone: the Quick Switcher at the bottom, opening it, a keystroke | 12.6 ms, 3–6 ms |
| Terminal (no program, a full screen of colour): idle | 0.32 ms |
| Terminal: a full screen written each frame (the `cat` of a big file) | 0.31 ms |
| Terminal: scrolling a 10,000-line history | 0.33 ms |

The settings described themselves at every frame (`workspace.openSettings`'s description, 1 ms to
make, then copied twice): the window keeps it until a command runs (`Session::ran`), the
language changes or a second goes by. Settings › Hotkeys drew its 500 rows at every frame: those
out of view now only take their room, as the palette's and the explorer's.

The graph's frame, seen whole (20,000 notes, all in view): the simulation's tick 5.3 ms (already
spread over the cores), the links 4.6 ms, the dots 0.8, then egui's tessellation 4 ms (it copies
the links' mesh, 680,000 vertices, into its own). The links computed each dot's place twice per
link (340,000 times instead of 20,000) and each link's colour and width from its style: they are
now worked out once, and the mesh made with room for them all: the frame takes 1.3 ms less.

The file explorer reads the vault's tree again after every change of the files, a note saved
among them: autosave, while typing. It went through `vault.tree`'s JSON: 8.4 ms to read the
disk and write the JSON, 14 to 16 ms to read it back. It now takes the tree as it is
(`cmd::file::tree`): the frame after a save is the disk's 5 to 7 ms.

Next, for a phone (its cores some three to five times slower than this machine's): a note
saved while the Quick Switcher is open costs a frame of 11.5 ms here, as the explorer's: the
switcher reads the vault's files again (`switcher_files`, keyed on `Session::files_version`,
which every save bumps) though a note saved can't change the other files it lists. A version
of the vault's tree bumped only when a file is made, moved or deleted would spare both. (Seen as a frame of 25 ms
after switching tab, in `bench_frames_tabs`: the note typed into had just been saved.)

Right-to-left text (2026-11-20): the egui plugin that puts every painted text in its order (`ui::bidi`) costs 0.02 to 0.04 ms a frame, measured with and without it on the same build (the note of 200,000 lines idle: 1.143 and 1.165 ms; typing: 9.67 and 9.76 ms; the file explorer idle: 1.30 and 1.22 ms, noise). These runs are slower than the 2026-11-10 column on this machine with or without it: not from this change.

The map of subjects (2026-12-24, other work running on the machine; `bench_frames_map`, 20,000 notes and
40,000 links): 3.8 ms a frame with everything in view, zooming or gliding, 1.8 among the notes. It has
no simulation, and its lands are one mesh.

## Extensions

A note of three queries over the vault of 20,000 notes, twelve modules on, icons in the explorer and the calendar open (2026-12-24, `bench_frames_modules`, 24 threads, while other builds ran):

| | |
|---|---|
| Reading the vault for the modules, all of it, on a thread | 48 ms |
| A table of 500 rows; a list; 200 tasks by note, on a thread | 18, 16, 40 ms |
| Frames meanwhile | 0.9 ms, 2.3 ms at most |
| Idle, scrolling, typing | 0.6, 0.6, 0.5 ms |
| The frame after a save (its note is read again, alone) | 10 ms |

Nothing reads the vault until something asks it a question: opening notes, a calendar, a homepage with modules on doesn't (`opening_notes_reads_no_vault`). An idle window sleeps (`a_window_over_a_large_vault_goes_to_sleep`). The memory the modules' view of the vault takes is not measured.

## The engine: a command

| Command | Before | 2026-10-23 | 2026-11-10 |
|---|---|---|---|
| `vault.open` (20,000 notes) | 470 ms | 500 ms | 215 ms |
| `vault.refresh`, nothing changed (each time the window gets the focus) | — | 47 ms | 7.8 ms |
| `search.global`, a common word (first 200 notes found) | 88 ms | 7 ms | 6.8 ms |
| `search.global`, no match (every note read) | not measured | 27 ms | 25 ms |
| `nav.quickSwitcher`, a keystroke | 22 ms | 5.5 ms | 4 ms |
| `link.mentions` with unlinked mentions (every note read) | 790 ms | 95 ms | 85–91 ms |
| graph tick (the simulation's step, once per frame) | 16.4 ms | 6.9 ms | 6.9 ms; 2026-12-25: 3.7 ms |
| `graph.data` (300 ticks of layout, then JSON) | 5,000 ms | 2,060 ms | 2,000 ms; 2026-12-25: 1,160 ms |
| `text.insert` in a note of 200,000 lines | 2.8 ms | 3.0 ms | 1.7 ms |
| `text.enter` in a note of 200,000 lines | — | 5.5 ms | 1.2 ms |
| `edit.undo` in a note of 200,000 lines | 5.4 ms | 5.7 ms | 2.9 ms |
| `find.replace` all, 200,000 lines | 12 ms | 12 ms | 11 ms |
| `file.save`, 200,000 lines, atomic | 9.5 ms | 8.6 ms | 10–19 ms (varies from run to run: the disk) |
| `file.exportPdf`, 10,000 lines | 167 ms | 177 ms | 182 ms |
| `canvas.moveCard`, 10,000 cards (saved) | 5.3 ms | 5.3 ms | 5.5–11 ms (varies with the disk; the version before as much) |

The map of subjects (`bench_map`, 2026-12-24; budgets 10 s from nothing, 0.2 s after an edit): 20,000
notes drawn from nothing in 7.7 s (37 s on one core, 258 MB at the peak), found in the cache in 58 ms,
brought up to date after an edit in 46 ms, `link.related` 6 ms. The other sizes:
[semantic-map.md](semantic-map.md#what-it-costs).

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
   both. Reading the notes is shared out between the cores (`geom::parallel`), in batches,
   the results in the vault's order (the same answer on one core and on sixteen).
8. **The graph's repulsion** allocated a stack per dot and ran on one core: one stack per
   thread, the dots shared out between the cores (bit-identical results).

## Beside Obsidian (2026-12-12)

Obsidian 1.15.1 on the same data (the vault of 20,000 notes, the note of 200,000 lines),
observed black-box: a keystroke in the Quick Switcher 27 ms (Pyrite 2.9), a search with no
match 150–200 ms (26), typing in the huge note 24 ms of work (5.6 for the whole frame), launch
until the vault is indexed 3.4 s warm, 12 s cold (0.5), about 4 GB of memory (370 MB). The
conditions and the whole table: [obsidian-settings-study.md](obsidian-settings-study.md)
§ Measured beside Pyrite.

## Slowdowns found by bisection (2026-12-12)

The engine's searches, run beside the version of 2026-11-10 (`git worktree`, same machine,
same fixtures), had grown slower: `git bisect run` on the benchmark found the commits.

| Command (20,000 notes) | 2026-11-10 | Before the fix | 2026-12-12 |
|---|---|---|---|
| `search.global`, no match (every note read) | 26 ms | 50 ms | 26 ms |
| `search.global`, a common word | 7 ms | 11 ms | 7 ms |
| `nav.quickSwitcher`, a keystroke | 3.6 ms | 7.0 ms | 3.75 ms |
| `search.global tag:` | 3.2 ms | 9.2 ms | 9.0 ms (kept: see below) |
| `search.global /regex/` | 3.6 ms | 7.2 ms | 7.3 ms (kept) |

- **Ignore Accents** (#33, 2026-11-20) folded every text compared character by character,
  through a buffer, where `str::to_lowercase` had gone through ASCII at once: every note read
  twice as slowly. ASCII is folded at once again (`query::Compare::fold`; a test checks it
  folds as character by character).
- **The Quick Switcher's missing notes** (#35, M16): each keystroke resolved and sorted every
  link target of the vault. They are kept until the links change (`Session::switcher_missing`).
- **The search's order** (#29, 2026-11-11): a search sorts every note found, up to 1,000, before
  keeping the first 200 (it used to stop at 200, in the vault's order, so the 200 shown were not
  the first by name). A query many notes match (a tag, a regular expression) reads more notes:
  the price of a right order, well under the budget of 200 ms; kept.

## What the second pass found and fixed (2026-11-10)

9. **The status bar counted every word of the note at every frame** (58 % of an idle frame
   on 200,000 lines): `model::WordCounter` keeps each line's count and counts again only the
   lines that changed (found by their blocks' addresses, as the editor's structure is kept).
10. **The table commands' state read every table of the note at every frame** (to know
   whether the caret is in one): `render::table::table_at` reads around the line only; a
   proptest checks it answers what the full scan does.
11. **`Session::run` classified every line after every command, Enter twice**:
   `Document::reclassify_changed` classifies the lines that changed and what a fence opened or
   closed there reaches (proptest against the full pass). The rollback and the undo step share
   one copy of the note, and undo and redo move the notes instead of copying them twice.
12. **The search pane laid out every result's lines at every frame** (1,600 snippets, each
   parsed as Markdown and styled): only those in view, the others keep their measured place.
13. **A style asked for again cascaded a default style** (allocating its font list and
   variables) and looked each ancestor up with SipHash: one lookup, a fast hash, no
   allocation (`StyleCache::get_under`). The font of a text run no longer allocates either.
14. **A vault was read on one core**: its notes are read and parsed on every core
   (`graph::read_note`, then indexed in the vault's order), its folders listed on every core,
   each file's stamp taken from the listing; a note's path is shared in the index
   (`VaultPath` holds an `Arc<str>`).
15. **The tags pane merged the notes of every tag** into its parents' sets: only a parent of
   several needs it.
16. **A board seen from afar drew 5,000 egui curves**: with more than 300 arrows in view they
   are one mesh of straight pieces (`ui::lines::LineBatch`, the graph's).

Tried and dropped (measured, no gain): the graph's link pass with each dot's position and
speed side by side; inserting the quadtree's dots in Z order; summing the centres of mass
instead of averaging them as they come. The quadtree's build (about 3.7 ms of the 6.9 ms
tick) is bound by reading its cells, not by these.

## What to optimize next

Ranked by what a person would feel first.

1. **The graph's frame** (11 ms on 20,000 notes, the budget is 16; 15 until 2026-12-25, when the
   quadtree was built from sorted dots and the lines shared between the cores): the simulation's
   tick 3.7 ms, the dots' circles and the copy of 680,000 vertices the rest. A slower computer
   feels it from some 5,000 notes. Ticking on a thread of its own would leave more room.
2. **`graph.data` and `graph.exportSvg` lay the graph out for 300 ticks** before answering:
   1.2 s on 20,000 notes. An agent asking for the data waits. Options: answer the positions of
   the window's layout when one is open; fewer ticks for big graphs; the tick above.
3. **Every command on a note of 200,000 lines still copies the list of its lines** once (the
   rollback; 40 % of what typing costs there): a list in shared chunks (copying a chunk
   only when one of its lines changes) would make the copy nearly free. `Document::blocks` is
   used in 200 places: a type of its own first.
4. **`insert_text` adds up the note's length** to check the size limit (0.3 ms on 200,000
   lines): a length kept as the note changes would answer at once, once `blocks` is private.
5. **`link.mentions` still reads every note** (85–90 ms on 20,000, only while the unlinked
   mentions are open): a word index (name → notes), kept with the link index, would answer
   without reading.
6. **The first frame of the graph** (130 ms) builds the data and the first layout on the UI
   thread.
7. **Memory** is not measured yet. A benchmark should report the process's peak.

Not measured yet: PDF export of a note longer than 2,000 pages (refused by design:
`MAX_PAGES`), embeds and Mermaid diagrams in bulk, a theme with thousands of rules.
