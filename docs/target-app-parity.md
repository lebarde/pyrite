# Pyrite parity with Obsidian 1.8.10

> **Last reviewed:** 2026-10-17 · **Last updated:** 2026-10-17 · **Change:** major (first version) · **Target:** Obsidian 1.8.10

The authoritative assessment of how close Pyrite is to Obsidian 1.8.10. [`ROADMAP.md`](../ROADMAP.md)
summarizes it; [`gaps.md`](gaps.md) itemizes every shortfall; the generated catalog coverage is
[`parity-checklist.md`](parity-checklist.md).

## Method

- **What we measure against:** Obsidian 1.8.10 (exact version, platform, how the version was read).
- **How:** black-box observation only (AGENTS.md § Clean room): its UI with synthetic documents,
  its public documentation, file *listings* of its installation. Observations live in
  `plan/observations/` (local, never committed).
- **Measured numbers** come from tools (`cargo xtask parity`, `cargo xtask stats`, benchmarks).
- **Estimated numbers** are depth × weight sums over the tables below; each row says its evidence.
- **Hours** are agent wall-clock, calibrated on this repo's merged work (lines and hours per PR).

## Feature areas

Percent is depth and fidelity against Obsidian 1.8.10, not presence. Weight is the estimated share of
a typical user's time in the area (the column sums to 100).

| Area | Weight | Parity | Hours | Evidence and what's missing |
|---|---|---|---|---|
| Editing basics (typing, caret, selection, undo) | 25 | 20% | ~15 | `tests_behavior.rs` · basic blocks working |
| Markdown formatting (headings, lists, code) | 20 | 10% | ~25 | bold, italic, headings only |
| Vault & File operations (notes, folders, atomic save) | 20 | 10% | ~20 | basic file save/new in engine |
| Wikilinks & Link graph (resolution, backlinks) | 15 | 0% | ~25 | not started |
| Navigation & Search (Quick Switcher, search, palette) | 10 | 5% | ~20 | registry exists, UI missing |
| Visualizations & Properties (Graph, Canvas, YAML) | 10 | 0% | ~40 | not started |

Weighted feature depth: **Σ weight × parity / 100 ≈ 9.5%**.

## Readiness numbers

| Audience | Ready | Hours to ~95% | Work that dominates |
|---|---|---|---|
| Full target | ~0% | ~700 h | everything (canvas, graph, plugins, themes) |
| Mainstream user | ~0% | ~250 h | core workflows, wikilinks, search, multi-pane |
| Essentials user | ~5% | ~110 h | the alpha gate (vault, explorer, editor, backlinks) |

Discounts applied to the mainstream and essentials numbers (each with its evidence):
stability on real machines, exchanging files with Obsidian 1.8.10 users, interaction fidelity.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-17 | major | First version |
