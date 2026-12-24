# Pyrite roadmap

> **Last reviewed:** 2026-11-09 · **Last updated:** 2026-12-24 · **Change:** minor (the map of subjects) · **Target:** Obsidian 1.15.1

**Stage: beta** (version 0.8.3 on 2026-12-18, fixes for Android after 0.8.2 on 2026-12-17, 0.8.1 and 0.8.0 on 2026-12-16, the owner's calls, by platform: beta on Linux and Android; Windows and macOS beta, built and tested by the CI but not yet tried by hand; iOS and iPadOS a preview, checked in the simulator, an unsigned `.ipa` to install yourself. Before: alpha, 0.7.6 on 2026-12-15, 0.7.5 and 0.7.4 the same day; 0.7.3 on 2026-12-14, 0.7.2 on 2026-12-12, 0.7.1 the same day; 0.7.0 on 2026-12-11; 0.6.0 validated on 2026-11-12; 0.5.0 reached on 2026-11-04).

Pyrite aims for the workflow of Obsidian 1.15.1 (1.8.10 until 2026-11-20), then goes further on speed, openness and agent control. This page says where the project stands and what comes next; what landed is in [`CHANGELOG.md`](CHANGELOG.md).

## A new version (the owner's decision, 2026-11-09)

The objectives change, so Pyrite moves to a new version: the owner validated it as 0.6.0 on 2026-11-12, still at the alpha stage.

The parity percentage fell with this change, and that is intended: 100 % measured a catalog of 79 features, 52.2 % measures one of 209. It is the new baseline.

Once the project is ready, the owner starts a new working session from a clean context, to implement the features of the [inventory](docs/obsidian-inventory.md).

## The target moves to 1.15.1 (the owner's decision, 2026-11-20)

Obsidian 1.15.1, the version on the owner's machine, is now the target, observed black-box (its commands first: [inventory](docs/obsidian-inventory.md#observed-in-obsidian-1151-gap-33)). The percentage fell again, on purpose: 88.1 % of 243 features became 73.8 % of 290. Pyrite keeps its own keyboard shortcuts.

## The beta gate (confirmed by the owner on 2026-12-16, with 0.8.0)

Beta was reached when all of these held, and the owner said so:

- the [alpha gate](CHANGELOG.md#the-alpha-gate-as-passed-on-2026-11-04) still passes;
- none of the owner's open bugs loses work or stops daily use;
- the everyday gaps are closed: editing (#26, Vim aside), links and navigation (#27), files (#28);
- Linux has an installable package; Windows and macOS are either tried by hand or named as not supported in this version (#10);
- the owner has used it by hand on a real vault, as for alpha.

The parity percentage is not part of the gate: it counts features, whatever their use.

## Work order

[`docs/gaps.md`](docs/gaps.md) is the ranked list and decides. In short (the order is the agent's proposal, not confirmed by the owner):

1. The owner's bugs (`bugs/`, the owner's private folder) and requests (the side panels by a swipe of the finger, asked and done on 2026-11-22: #35 [M42](docs/obsidian-mobile.md)).
2. What is left of earlier work: platforms and packaging (#10), PDF export (#13), the code review (#23).
3. Milestone P, the widened catalog: editing (#26), links and navigation (#27), files (#28), then core plugins (#25), search (#29), canvas (#30), media (#31).
4. Bases (#24), which Obsidian gained after 1.8.10: done on 2026-11-10 but for the map view.
5. What 1.15.1 adds (#33): mostly small commands, taken with the everyday gaps of step 3.
6. Extensions (#14): the contract, twelve modules and the trial X0 done on 2026-12-24 (the owner's order); external extensions wait for the owner's decisions.

## Milestones

Done: the skeleton and vault model (M0, M1), Markdown editing and rendering (M2), the shell (M3), properties (M4), panes (M5), graph and canvas (M6), data safety and speed (S), theming (T).

| # | Milestone | State | Remaining (estimated) |
|---|---|---|---|
| M7 | Platforms, packaging, PDF export, 1.0 release (#10, #13) | in progress: the packages and the GitHub workflows made ([packaging.md](docs/packaging.md)); the release is the owner's call | ~10 h |
| R | Refactoring ([refactoring.md](docs/refactoring.md), #23): long functions, crate boundaries, explanations | R1–R6, R8 and R9 done, R7 under way | ~12 h |
| P | The widened catalog (#25–#31, [inventory](docs/obsidian-inventory.md)) | under way (#26, #27 but for Vim and the rest of the URI scheme; #28 and #29 done; #31 but for playing sounds and videos and selecting a PDF's text) | ~150 h |
| B | Bases (#24) | done on 2026-11-10 (the map view waits: map tiles need the network, the owner's call) | — |
| C | The map of subjects ([semantic-map.md](docs/semantic-map.md)), scheduled by the owner on 2026-12-24 | the map by the notes' words, then by a language model (run in Pyrite, or a server's), done on 2026-12-24 | — |
| X | Extensions and the Obsidian plugin bridge ([extensions.md](docs/extensions.md), #14) | the contract, twelve modules and the trial done on 2026-12-24; external extensions wait for the owner; the bridge designed | ~330 h, the bridge's |

## Numbers (2026-11-10)

Measured by a tool that can be re-run. Never present an estimate as a measurement.

| Number | Value | Source |
|---|---|---|
| Catalog coverage | 75.1 % (157 / 209); the rows come from public documentation, and a covered row says a command exists, not that it matches Obsidian in depth | `cargo xtask parity`, [checklist](docs/parity-checklist.md) |
| Commands, tests | 333 commands, 736 tests | `cargo xtask stats` |
| Code | 80,628 lines of Rust, 52,463 of them code outside the tests, in 14 crates | `cargo xtask stats` |
| Speed | every frame within 16 ms on colossal data | `cargo xtask bench`, [performance.md](docs/performance.md) |

## Where things are

| File | What it holds |
|---|---|
| [`AGENTS.md`](AGENTS.md) | the project's rules |
| `bugs/` | the owner's bugs and ideas, one file each; private, ignored by git |
| [`docs/gaps.md`](docs/gaps.md) | the ranked work list |
| [`docs/obsidian-inventory.md`](docs/obsidian-inventory.md) | what Obsidian has and Pyrite doesn't |
| [`docs/parity-checklist.md`](docs/parity-checklist.md) | the catalog against the commands (generated) |
| [`docs/behavior-parity.md`](docs/behavior-parity.md), [`ui-parity.md`](docs/ui-parity.md), [`file-format-parity.md`](docs/file-format-parity.md) | how Pyrite follows Obsidian, in detail |
| [`docs/code`](docs/code/Start%20here.md), [`architecture.md`](docs/architecture.md) | how the code is built |
| [`docs/refactoring.md`](docs/refactoring.md), [`performance.md`](docs/performance.md) | the code's health |
| [`docs/theming.md`](docs/theming.md), [`mcp.md`](docs/mcp.md), [`control-protocol.md`](docs/control-protocol.md), [`extensions.md`](docs/extensions.md), [`harness/`](docs/harness/README.md) | references and designs |
| [`docs/semantic-map.md`](docs/semantic-map.md) | the map of subjects: how it is made, how good it is, with a language model and without |
