# Pyrite architecture

> **Last reviewed:** 2026-10-17 · **Last updated:** 2026-10-17 · **Change:** major (first version) · **Target:** Obsidian 1.8.10

How Pyrite is built today. Rules for working in the code are in [`AGENTS.md`](../AGENTS.md).

## Layers

Enforced by `cargo xtask layers`: a crate may only depend on crates in strictly lower layers;
nothing below L6 depends on a UI toolkit; every crate is registered in `xtask/src/layers.rs`.

| Layer | Crate | Job |
|---|---|---|
| L0 | `geom` | units, measurement parsing, clamping helpers |
| L1 | `model` | document model (`Arc`-shared blocks), edit primitives with checked positions |
| L2 | `formats` | native JSON and plain-text readers/writers (bytes in, bytes out) |
| L4 | `engine` | `Session` (document, selection, undo, file, access), command registry, catalog, I/O |
| L5 | `agent` | control protocol, keyed TCP control channel, MCP server |
| apps | `pyrite-cli` | `commands`, `run`, `convert`, `inspect`, `parity`, `mcp`, `serve` |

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
| 2026-10-17 | major | First version |
