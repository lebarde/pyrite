# Pyrite architecture

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-20 · **Change:** minor (G4.2: style and render layers) · **Target:** Obsidian 1.8.10

How Pyrite is built today. Rules for working in the code are in [`AGENTS.md`](../AGENTS.md).

## Layers

Enforced by `cargo xtask layers`: a crate may only depend on crates in strictly lower layers;
nothing below L6 depends on a UI toolkit; every crate is registered in `xtask/src/layers.rs`.

| Layer | Crate | Job |
|---|---|---|
| L0 | `geom` | units, measurement parsing, clamping helpers |
| L1 | `model` | document model (`Arc`-shared blocks), edit primitives with checked positions |
| L2 | `formats` | Markdown (lossless), native JSON and plain-text readers/writers (bytes in, bytes out) |
| L2 | `style` | themes in a CSS subset: parser with diagnostics, cascade over a style tree, cache ([theming.md](theming.md)) |
| L3 | `render` | Markdown lines to styled runs: inline syntax, style nodes, Source / Live Preview / Reading |
| L4 | `engine` | `Session` (document, selection, undo, file, access, appearance), command registry, catalog, I/O |
| L5 | `agent` | control protocol, keyed TCP control channel, MCP server |
| apps | `pyrite-cli` | `commands`, `run`, `convert`, `inspect`, `parity`, `mcp`, `serve` |

## The document is its Markdown source

A block is one source line, verbatim: `text` holds `- [ ] buy milk` or `## Plan`, prefix
included, and `Pos` offsets point into that line. `kind` is *derived*: `model::line::classify`
reads the prefix, `Document::reclassify` adds code fences (which depend on the lines before) and
runs after every command in `Session::run`, so typing `# ` makes a heading. `Block::content()`
is the text after the prefix. Formats read and write lines unchanged; `Document::source`
(`SourceStyle`) keeps what lines don't carry (CRLF, BOM, final newline, the frontmatter as
written), so an unedited note is saved byte for byte. Rendering (bold, links, hidden markers)
is derived from the text too, never stored.

## Data flow

1. **Open:** `engine::io` checks the path against `FileAccess`, picks a reader by extension,
   caps the size and validates the document.
2. **Edit:** every action is a command id run through `Session::run`, which snapshots for undo
   (blocks are `Arc`-shared, so snapshots are cheap), rolls back on error and catches panics.
3. **Save:** `engine::io` writes to a temporary sibling, syncs it and renames it over the file.

## Testing and gates

- Structural tests over the whole registry: unique ids, documented params, valid examples,
  undo restores after every example, junk params never panic, failed commands change nothing.
- Behaviour tests pinned to [`behavior-parity.md`](behavior-parity.md).
- Property tests (`proptest`) on the model and the parsers.
- `cargo xtask ci` before every commit.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-20 | minor | G4.2: `style` (CSS themes on a style tree) and `render` (styled runs) crates |
| 2026-10-20 | minor | G4.1: blocks are verbatim source lines, kinds derived, lossless Markdown |
| 2026-10-17 | major | First version |
