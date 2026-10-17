# Pyrite roadmap

**Stage: pre-alpha** · next: alpha (the core workflows of [the alpha gate](docs/roadmap.md#alpha-gate-core-workflows) end to end)

> **Last reviewed:** 2026-10-17 · **Last updated:** 2026-10-17 · **Change:** major (first version, from the Forge templates) · **Target:** Obsidian 1.8.10

Pyrite aims for complete parity with Obsidian 1.8.10, then goes further on speed, openness and
agent control. This page is the summary; the assessment is
[`docs/target-app-parity.md`](docs/target-app-parity.md), the work list is
[`docs/gaps.md`](docs/gaps.md), and milestones and the current focus are in
[`docs/roadmap.md`](docs/roadmap.md).

## Headline numbers (2026-10-17)

| Number | Value | Kind |
|---|---|---|
| Catalog coverage | 27.9% (19 / 68) | measured (`cargo xtask parity`) |
| Feature depth (weighted) | ~9.5% | estimated ([method](docs/target-app-parity.md#method)) |
| Ready for real work | ~5% (essentials) | estimated |
| Commands / tests / code | `cargo xtask stats` | measured |
| Remaining to alpha | ~110 h | estimated, calibrated on Phase 0/1 |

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

## Progress log

| Date | What landed |
|---|---|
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
| 2026-10-17 | major | First version |
