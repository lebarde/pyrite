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
| Editing basics (typing, selection, undo) | 30 | 20% | ? | `tests_behavior.rs` |
| Formatting | 20 | 5% | ? | bold, headings only |
| Files | 20 | 5% | ? | native JSON and text only |
| Everything else | 30 | 0% | ? | not started |

Weighted feature depth: **Σ weight × parity / 100 ≈ 8%**.

## Readiness numbers

| Audience | Ready | Hours to ~95% | Work that dominates |
|---|---|---|---|
| Full target | ~0% | ? | everything |
| Mainstream user | ~0% | ? | core workflows, file exchange, stability |
| Essentials user | ~0% | ? | the alpha gate |

Discounts applied to the mainstream and essentials numbers (each with its evidence):
stability on real machines, exchanging files with Obsidian 1.8.10 users, interaction fidelity.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-17 | major | First version |
