# Pyrite architecture

> **Last reviewed:** 2026-10-23 · **Last updated:** 2026-12-24 · **Change:** minor (the map of subjects: the atlas and embed crates, L2; the extensions) · **Target:** Obsidian 1.8.10

How Pyrite is built today. Rules for working in the code are in [`AGENTS.md`](../AGENTS.md); the
structural debts and the plan to pay them are in [`refactoring.md`](refactoring.md).

## Layers

Enforced by `cargo xtask layers`: a crate may only depend on crates in strictly lower layers;
nothing below L6 depends on a UI toolkit; every crate is registered in `xtask/src/layers.rs`.

| Layer | Crate | Job |
|---|---|---|
| L0 | `geom` | units, measurement parsing, clamping helpers; work shared out between the cores (`parallel`) and crowds of dots (`quadtree`) |
| L0 | `icon` | the application icon drawn from `assets/pyrite.svg`, and its files for the packages (PNG, ICO, ICNS) |
| L0 | `build` | the build's identifier (its commit, `-dirty` when files were changed since), shown beside the version; the apps only depend on it, since it is built again whenever a source changes |
| L0 | `value` | what queries compute with: numbers, texts, dates, lengths of time, and the formats of dates |
| L1 | `model` | document model (`Arc`-shared blocks), edit primitives with checked positions |
| L2 | `formats` | Markdown (lossless), native JSON and plain-text readers/writers (bytes in, bytes out) |
| L2 | `style` | themes in a CSS subset: parser with diagnostics, property table, cascade over a style tree, the tree's vocabulary, cache ([theming.md](theming.md)) |
| L2 | `embed` | texts turned into vectors by a small language model, for the map of subjects ([semantic-map.md](semantic-map.md#with-a-model)) |
| L2 | `atlas` | the map of subjects: texts in; places, regions, names and coasts out, the same bits on every machine ([semantic-map.md](semantic-map.md)) |
| L2 | `terminal` | a terminal: the program in a pseudo-terminal and xterm's emulation (`alacritty_terminal`), the view read out as runs of cells; needs none of ours, below the engine, which keeps a terminal in a tab; never built for the web (`NATIVE_ONLY` in `xtask/src/layers.rs`) |
| L3 | `render` | Markdown lines to styled runs: inline syntax, style nodes, Source / Live Preview / Reading |
| L3 | `extend` | the contract of extensions: what a module says of itself, what it may ask, the widgets it draws, the vault as it sees it ([extensions.md](extensions.md)) |
| L3 | `modules` | Pyrite's own extensions, turned on one by one; they know `extend` and nothing of the engine |
| L4 | `engine` | `Session` (document, selection, undo, file, access, appearance, workspace, clipboard), command registry, vault index, catalog, I/O |
| L4 | `harness` | the AI assistant, whatever the application and the model: conversation, permissions, the port an engine fits ([harness](harness/README.md)) |
| L5 | `assistant` | what the assistant is and can do in a vault: its tools, the conversation as the window and an editor share it (`Talk`), the dream and what it proposes, the Agent Client Protocol (`acp`) |
| L5 | `harness-rig` | the assistant's engine, over Rig: only the apps name it |
| L5 | `agent` | control protocol, keyed TCP control channel, MCP server |
| L6 | `ui` | egui front end: the rendered editor, file explorer, backlinks panel, palette and Quick Switcher, all styled by the CSS theme |
| apps | `pyrite` | the desktop app (eframe): `--vault DIR`, `--vault-here`, `--no-vault`, `--sample`, `--control PORT`, a file to open, a folder (the vault it is in, else a temporary vault); without a vault or note named, the last vault opened (`vault.openLast`, list in the user's cache folder: `engine::recent`); saves on exit |
| apps | `pyrite-cli` | `commands`, `run`, `convert`, `inspect`, `parity`, `mcp`, `serve` |
| tooling | `xtask` | `ci` (fmt, clippy, tests, assets, layers, docs, parity, wasm), and each gate alone: `layers`, `assets`, `docs`, `parity`, `wasm`; `stats` (`--comments`, `--functions`); `bench` (performance on colossal data, not a gate); `package` (the packages of a target, [packaging.md](packaging.md)) |

## The document is its Markdown source

A block is one source line, verbatim: `text` holds `- [ ] buy milk` or `## Plan`, prefix
included, and `Pos` offsets point into that line. `kind` is *derived*: `model::line::classify`
reads the prefix, `Document::reclassify` adds code fences (which depend on the lines before) and
runs after every command in `Session::run`, so typing `# ` makes a heading. `Block::content()`
is the text after the prefix. Formats read and write lines unchanged; `Document::source`
(`SourceStyle`) keeps what lines don't carry (CRLF, BOM, final newline, the frontmatter as
written), so an unedited note is saved byte for byte. Rendering (bold, links, hidden markers)
is derived from the text too, never stored.

## The vault index

`vault.open` reads every note (capped, through `engine::io`) into `LinkGraph`: outgoing links
and tags per note, notes resolved like Obsidian (exact path without `.md`, else the shortest
path with that note name, both hash lookups). Every change is local: a note's own links and
tags are withdrawn and added again, and a note that appears or goes away re-resolves only the
links that name it (an index from link key to the notes linking to it). `vault.open` makes
every note known before resolving any link, so opening is linear: 5,000 notes in 0.49 s
(release, 2026-10-21). `crate::vault` keeps it current on save, rename, move and delete.

Changes made by other programs (`crate::disk`): Pyrite remembers each file's stamp
(modification time, size) when it reads or writes it. A save over a changed file is refused
(`CmdError::Conflict`, then `file.resolveConflict`); `vault.refresh`, run by the window when it
gets the focus back, reloads clean open notes, flags an edited one, and indexes again only the
notes whose stamp changed. Snapshots of earlier versions (`crate::recovery`) live in the user's
cache folder, outside the vault.

The vault's own state lives in its hidden `.pyrite/` folder (appearance, themes, snippets); deleted notes go to
`.trash/`.

## The map of subjects

`engine::vault_map` reads the notes that changed, `crates/atlas` places them by what they say, and the
result lives in the user's cache folder, never in the vault. A big vault takes seconds, so the work is a value
(`vault_map::Work`) that needs nothing of the session: the window runs it on a thread
(`ui::map_work`), and its commands answer from the last map drawn; the command line and
agents without a window run it where they are ([semantic-map.md](semantic-map.md)).

## From a line to pixels

`crates/render` turns a block into runs (source range, style nodes, shown / hidden /
replaced), and table rows into cells; `crates/style` computes each run's style from its node
path; `crates/ui` assembles runs into an egui galley per line, keeps a shown↔source map for the
caret, selection and clicks, caches layouts per block (`Arc<Block>` identity, view, width,
theme) and paints only visible lines. See [theming.md](theming.md) for the node vocabulary.

A frame lays out only the lines in view and those around the caret, so a note of 200,000
lines costs the same as a page: `editor::structure` says what each line is (code, table row,
callout, formula, diagram, folded; kept while the note doesn't change, followed through edits
of plain lines), `editor::heights` where each line sits (measured once laid out, estimated
before, kept through edits by the blocks' identity) ([performance.md](performance.md)).

## Data flow

1. **Open:** `engine::io` checks the path against `FileAccess`, picks a reader by extension,
   caps the size and validates the document. Opening another note first saves the current one
   when it has a file, and refuses to drop an unsaved new note (`discard` to override); a
   loaded document starts a fresh undo history and is not dirty.
2. **Edit:** every action is a command id run through `Session::run`, which snapshots for undo
   (blocks are `Arc`-shared, so snapshots are cheap), rolls back on error, catches panics and
   re-derives block kinds.
3. **Save:** `engine::io` writes to a temporary sibling, syncs it and renames it over the file;
   the desktop app saves 2 s after typing pauses and on exit. The save does not yet check
   whether the file changed on disk since it was read, so it can overwrite an outside change
   ([gaps.md](gaps.md) #16).

## Session and tabs

`Session` holds window-wide state (vault, index, appearance, options, workspace, agents) and the
active tab, `Session::tab`: one `tabs::Tab` value (note, selection, file, dirty flag, undo and
redo, graph view, canvas). The other tabs wait whole in `tabs::Tabs` and change places with it
when they become active, so every command works on `s.tab` unchanged. A failed command puts the
whole tab and the layout back. The panes are a tree (`panes::Layout`): each pane holds its tab
ids in its tab bar's order and shows one; the focused pane shows the active tab, and
`Session::tabs` lists the tabs pane after pane ([refactoring.md](refactoring.md), R1).

## Command parameters

A command's parameters are a struct declared with `params!` (`engine::params`): serde reads the
caller's JSON into it (camelCase names, unknown fields refused) and the same declaration gives
its `Shape` (fields, JSON Schema, defaults, docs). `CommandSpec::new` takes `fn(&mut Session,
P) -> CmdResult`; the summary `params`, `CommandSpec::schema`, the palette's form, MCP and the
hostile test all come from the shape ([refactoring.md](refactoring.md), R3).

## Extensions

`engine::plugins` turns modules on and off: the registry is made again with their commands (`Session::run` treats them as any other), their settings are read from the vault, the events a command caused are told to them once it has ended. A module is one value for every session, without state: what it keeps, the session keeps. It sees the vault through `plugins::index`, read on a thread when a drawing asks for it, then only the notes whose stamp changed; `ui::widgets` paints the tree of widgets it answers, drawn on a thread too when the vault is large, and keeps it until what it was drawn from changes. An embedded drawing, a table's cell, a card: the Markdown in them is laid out by the note's own code (`ui::editor::page`). See [extensions.md](extensions.md).

## Testing and gates

- Structural tests over the whole registry: unique ids, typed params (`params!`), examples that
  fit their schema, undo restores after every example, junk params never panic (also junk
  made from each schema: wrong types, huge, negative, unicode, missing, unknown fields), failed
  commands change nothing.
- Behaviour tests pinned to [`behavior-parity.md`](behavior-parity.md).
- Property tests (`proptest`) on the model and the parsers (Markdown round trip, CSS, inline syntax, table rows).
- UI tests with `egui_kittest` (clicks, keys, the palette, the explorer, autosave); headless
  screenshots from a throwaway harness for looking at the result (not in CI).
- Benchmarks (`cargo xtask bench`): ignored tests `bench_*` in the engine (commands) and the
  window (frames) on generated colossal data (`engine::synthetic`), timed in release
  ([performance.md](performance.md)).
- `cargo xtask ci` before every commit.
