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
| Catalog coverage | see [`docs/parity-checklist.md`](docs/parity-checklist.md) | measured (`cargo xtask parity`) |
| Feature depth (weighted) | ~0% | estimated ([method](docs/target-app-parity.md#method)) |
| Ready for real work | ~0% | estimated |
| Commands / tests / code | `cargo xtask stats` | measured |
| Remaining to alpha | ~? h | estimated, calibrated on this repo's history |

"Measured" numbers come from a tool and can be re-run; "estimated" numbers say how they were
estimated. Never present an estimate as a measurement.

## By dimension

| Dimension | Parity | Hours to full | Doc |
|---|---|---|---|
| Features (depth) | 0% | ? | [target-app-parity.md](docs/target-app-parity.md) |
| Behaviour and UI fidelity | 0% | ? | [behavior-parity.md](docs/behavior-parity.md) · [ui-parity.md](docs/ui-parity.md) |
| File formats | 0% | ? | [file-format-parity.md](docs/file-format-parity.md) |
| Stability | — | ? | [gaps.md](docs/gaps.md) |
| Performance | — | ? | [architecture.md](docs/architecture.md) |
| Platforms | — | ? | this page |
| Agent control | beyond Obsidian 1.8.10 | — | [mcp.md](docs/mcp.md) |

## Progress log

| Date | What landed |
|---|---|
| 2026-10-17 | Skeleton from the Forge templates: layered workspace, command registry with undo and rollback, catalog, CLI, control channel, MCP, xtask gates |

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-17 | major | First version |
