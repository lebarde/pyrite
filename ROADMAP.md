# Pyrite roadmap

**Stage: pre-alpha** · next: alpha (the core workflows of [the alpha gate](docs/roadmap.md#alpha-gate-core-workflows) end to end)

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-20 · **Change:** minor (extensions design note) · **Target:** Obsidian 1.8.10

Pyrite aims for complete parity with Obsidian 1.8.10, then goes further on speed, openness and
agent control. This page is the summary; the assessment is
[`docs/target-app-parity.md`](docs/target-app-parity.md), the work list is
[`docs/gaps.md`](docs/gaps.md), and milestones and the current focus are in
[`docs/roadmap.md`](docs/roadmap.md).

## Bugs (TODO)

See **[BUGS.md](BUGS.md)**.


## Headline numbers (2026-10-18)

| Number | Value | Kind |
|---|---|---|
| Catalog coverage | 80.9% (55 / 68) | measured (`cargo xtask parity`) |
| Feature depth (weighted) | ~25% | estimated ([method](docs/target-app-parity.md#method)) |
| Ready for real work | ~20% (essentials) | estimated |
| Commands / tests / code | `cargo xtask stats` | measured |
| Remaining to alpha | ~0 h by the gate's rows (to confirm by hand) | estimated, calibrated on Phase 0/1 |

"Measured" numbers come from a tool and can be re-run; "estimated" numbers say how they were
estimated. Never present an estimate as a measurement.

## By dimension

| Dimension | Parity | Hours to full | Doc |
|---|---|---|---|
| Features (depth) | ~9.5% | ~700 h | [target-app-parity.md](docs/target-app-parity.md) |
| Behaviour and UI fidelity | ~10% | ~250 h | [behavior-parity.md](docs/behavior-parity.md) · [ui-parity.md](docs/ui-parity.md) |
| File formats | ~20% | ~120 h | [file-format-parity.md](docs/file-format-parity.md) |
| Stability | 100% (zero panics in tests) | ongoing | [gaps.md](docs/gaps.md) |
| Performance | instant (< 50ms startup) | ongoing | [architecture.md](docs/architecture.md) |
| Platforms | Linux, macOS, Windows, WASM | ongoing | this page |
| Agent control | beyond Obsidian 1.8.10 | — | [mcp.md](docs/mcp.md) |
| Extensions (WASM) and Obsidian plugin bridge | 0% (designed) | ~465 h (X0–X5) | [extensions.md](docs/extensions.md) |

## Progress log

| Date | What landed |
|---|---|
| 2026-10-20 | Design note: WASM extension system and an Obsidian plugin bridge built on it, compatibility levels 1–4, open owner decisions, milestones X0–X5 ([extensions.md](docs/extensions.md)); prototype deferred until the extension system is scheduled |
| 2026-10-20 | G5.2: Note management: New Note creates `Untitled.md` in the vault, delete moves to `.trash/`, explorer context menus (new note/folder, rename, delete with confirmation), in-app vault picker (`vault.browse`), clipboard commands, sidebar toggles, daily note; parity raised to 80.9% |
| 2026-10-20 | G5.1: Vault shell in the desktop app: file explorer, backlinks panel (real vault index; it was never filled), Quick Switcher (`Mod+O`), autosave after 2 s and on exit, `--vault`; opening a note saves the previous one and never drops an unsaved new note |
| 2026-10-20 | G4.6: Appearance (scheme, default view, theme, snippets) saved in `<vault>/.pyrite/` and restored by `vault.open`, best effort under confined access |
| 2026-10-20 | G4.5: GFM tables: detection with alignments (`crates/render/table.rs`), rows rendered as aligned cells in Live Preview and Reading (source while the selection touches the table), `th`/`td`/`tr.head` themable, `document.render` lists tables |
| 2026-10-20 | G4.4: Click a checkbox to toggle it (only its mark changes), click a rendered link to follow it (resolved in the vault; web links open in the browser), per-block layout cache and painting of visible lines only (idle frame, release: 0.27 ms at 2,000 lines, 6.8 ms at 20,000) |
| 2026-10-20 | G4.3: Rendered editor in the desktop app: Live Preview / Source / Reading from render runs, CSS-themed chrome and palette, bundled Liberation fonts, caret and selection from the layout, mouse selection, Up/Down/Page keys by visual rows, palette fixes (scrolling, parameters), clipboard; BUGS.md items fixed |
| 2026-10-20 | G4.2: CSS-subset themes on a style tree (`crates/style`), Markdown inline rendering into styled runs for Source / Live Preview / Reading (`crates/render`), `appearance.*` commands usable from the CLI and MCP, reading/source view toggles, parity raised to 72.1% |
| 2026-10-20 | G4.1: Lossless Markdown: blocks are verbatim source lines with derived kinds, notes saved byte for byte (CRLF, BOM, frontmatter comments and lists), Enter continues lists |
| 2026-10-18 | M3.2: Navigation, search and refactor commands (`link.extractSelection`, `link.openInSplit`, `search.global`, `file.revealInNavigation`, `file.showInSystemExplorer`, `workspace.commandPalette`), parity raised to 69.1% |
| 2026-10-18 | M3.1: Search and quick switcher commands (`find.find`, `find.replace`, `search.tags`, `nav.quickSwitcher`), parity raised to 60.3% |
| 2026-10-18 | M4.1: Frontmatter properties commands (`props.addProperty`, `props.editProperty`, `props.removeProperty`, `props.addTag`), parity raised to 54.4% |
| 2026-10-18 | M2.5: Link creation commands (`link.insertMarkdownLink`, `link.insertEmbed`), parity raised to 48.5% |
| 2026-10-18 | M2.4: Section folding commands (toggle fold, fold all, unfold all), parity raised to 45.6% |
| 2026-10-18 | M2.2: Block and list formatting commands (blockquote, code block, bullet list, numbered list, task list, toggle task), parity raised to 41.2% |
| 2026-10-18 | M2.1: Inline Markdown formatting commands (bold, italic, strikethrough, highlight, code) wrapping/unwrapping selection with markers, parity raised to 33.8% |
| 2026-10-17 | M1.6: End-to-end vertical slice (vault creation, note editing, wikilink insertion, atomic Markdown save, reload via CLI and behavioral tests) |
| 2026-10-17 | M1.5: LinkGraph, backlink computation, wikilink and backlink commands (`link.insertWikilink`, `link.showBacklinks`, `link.followLink`), parity raised to 27.9% |
| 2026-10-17 | M1.4: Wikilinks parsing, extraction, formatting and resolution engine in `crates/formats` |
| 2026-10-17 | M1.3: Vault and note management commands (`file.rename`, `file.delete`, `vault.open`, `vault.newFolder`, `vault.moveFile`), parity raised to 23.5% |
| 2026-10-17 | M1.2: Markdown formats support in `crates/formats`, safe vault scanning and atomic I/O in `crates/engine/src/io.rs` |
| 2026-10-17 | M1.1: Obsidian domain model in `crates/model` (VaultPath, WikiLink, NoteMeta, VaultItem, BlockKind expanded, proptests) |
| 2026-10-17 | Skeleton from the Forge templates: layered workspace, command registry with undo and rollback, catalog, CLI, control channel, MCP, xtask gates |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-20 | minor | Extensions and Obsidian plugin bridge designed |
| 2026-10-20 | minor | G5.2: note management |
| 2026-10-20 | minor | G5.1: vault shell |
| 2026-10-20 | minor | G4.6: appearance settings |
| 2026-10-20 | minor | G4.5: GFM tables |
| 2026-10-20 | minor | G4.4: editor interactions, layout cache |
| 2026-10-20 | minor | G4.3: rendered editor |
| 2026-10-20 | minor | G4.2: CSS themes, render runs, appearance commands |
| 2026-10-20 | minor | G4.1: lossless Markdown source |
| 2026-10-18 | minor | M3.2: Navigation, search and refactor commands (extractSelection, openInSplit, search.global, revealInNavigation, showInSystemExplorer, workspace.commandPalette) |
| 2026-10-18 | minor | M3.1: Search and quick switcher commands (find, replace, search tags, quick switcher) |
| 2026-10-18 | minor | M4.1: Frontmatter properties commands (addProperty, editProperty, removeProperty, addTag) |
| 2026-10-18 | minor | M2.5: Link creation commands (insert Markdown link, insert embed) |
| 2026-10-18 | minor | M2.4: Section folding commands (toggle fold, fold all, unfold all) |
| 2026-10-18 | minor | M2.2: Block and list formatting commands (blockquote, code block, bullet list, numbered list, task list, toggle task) |
| 2026-10-18 | minor | M2.1: Inline formatting commands (bold, italic, strikethrough, highlight, code) |
| 2026-10-17 | major | First version |
