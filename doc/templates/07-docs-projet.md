# 07 · Les documents du projet

Les documents qui rendent le projet **pilotable par des agents** et **honnête sur son état**.
Ils sont en anglais (langue de travail usuelle des agents et des contributeurs) ; traduisez-les
si votre projet est francophone, en gardant les mêmes rubriques : `cargo xtask docs` vérifie la
ligne de statut `> **Last reviewed:** … · **Last updated:** … · **Change:** …` et la section
`## Revision history` (adaptez `xtask/src/docs.rs` si vous traduisez ces intitulés).

| Fichier | Rôle | Qui le met à jour |
|---|---|---|
| `AGENTS.md` | Le contrat de travail : règles non négociables, architecture, portes de qualité, protocole. Lu au début de chaque session. | le propriétaire ; les agents proposent |
| `CLAUDE.md` | Copie ou lien vers `AGENTS.md` pour les outils qui lisent ce nom. | — |
| `README.md` | La vitrine : ce que fait le logiciel, ce qui marche, comment l'essayer. | à chaque jalon |
| `ROADMAP.md` | Stade, chiffres clés (mesurés / estimés), journal de progression. | à chaque arc livré |
| `docs/target-app-parity.md` | L'évaluation : méthode, domaines pondérés, chiffres de préparation. | à chaque remesure |
| `docs/gaps.md` | La liste de travail classée : un manque par ligne, preuve, impact, heures. | à chaque manque fermé |
| `docs/roadmap.md` | Jalons, porte alpha, « Current focus ». | à chaque jalon |
| `docs/architecture.md` | Les couches telles qu'elles sont, le flux de données, les tests. | quand une crate change de rôle |
| `docs/behavior-parity.md` | Le comportement observé du logiciel de référence, ligne par ligne, avec le test qui le fige. | avec chaque changement de comportement |
| `docs/file-format-parity.md`, `docs/ui-parity.md` | Les grilles de parité détaillées par dimension. | avec le travail du domaine |
| `docs/control-protocol.md`, `docs/mcp.md` | Les interfaces pour les agents. | avec chaque méthode ajoutée |
| `docs/parity-checklist.md` | **Généré** par `cargo xtask parity`. Jamais édité à la main. | `cargo xtask parity` |
| `ATTRIBUTION.md` | Une ligne par fichier d'actif : auteur, source, licence. | dans le commit qui ajoute l'actif |
| `plan/STATUS.md`, `plan/execution-plan.md` | Notes locales (ignorées par git) : tâche en cours, plan détaillé, observations. | l'agent, à chaque session |

<!-- file: AGENTS.md -->
````markdown
# {{App}} — instructions for agents

{{App}} is a clean-room, open-source, Rust-native application targeting parity with
{{target}} — and going further on speed, openness and agent control. It runs natively on
macOS, Windows and Linux, and on the web via WASM.

## Start every session here

1. Read `plan/STATUS.md` (current milestone, next task), then that task in
   `plan/execution-plan.md`. `plan/` is local only (gitignored); if it's missing, start from
   [`ROADMAP.md`](ROADMAP.md), [`docs/gaps.md`](docs/gaps.md) and
   [`docs/roadmap.md`](docs/roadmap.md) (Current focus).
2. Check open pull requests before starting overlapping work (`gh pr list`).
3. Work autonomously (protocol below). Stop and ask only for decisions that belong to the owner.

## Never crash

People trust {{App}} with their work; a crash loses it. **This outranks feature work**: never
ship a feature through a panic path, and fix a crash before building on top of it.

- **No panics in non-test code:** no `unwrap()`, `expect()`, `panic!`, `unreachable!`, `todo!`,
  `unimplemented!`, no indexing `v[i]` / slicing `s[a..b]`; no `unsafe` (`unsafe_code = "forbid"`).
- **Errors are `Result<T, E>`** through the crate's error type and `?`. An unfinished feature
  returns an error or is disabled (`enabled` gives the reason); it never panics.
- **Input-derived numbers are hostile** (files, command params, control/MCP requests): `get()`
  instead of `[i]`, slice strings only at char boundaries, checked/saturating arithmetic, clamp
  sizes, cap allocations (`MAX_*` constants), bound recursion and loops.
- **Last-resort guard:** `Session::run` turns an escaped panic into an error and restores the
  document. It's a safety net, not a licence. Never set `panic = "abort"`.
- **Prove it:** every crash fix lands with a regression test.
  `crates/engine/src/tests.rs::hostile_params_never_panic` runs every command with junk
  params — keep it green.
- Production crate roots carry
  `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable, clippy::indexing_slicing)]`;
  new crates start with it. Tests may unwrap (`clippy.toml`).

## Assets: nothing from {{target}} or any proprietary product

**Non-negotiable.** Breaking it is the worst mistake you can make in this repo.

- Never copy, trace, screenshot-crop or recreate icons, images, templates, themes, fonts,
  cursors, sounds or any other asset from {{target}} or any other proprietary product. Not even
  "temporarily".
- Every asset is **original** (prefer drawing it in code), **public domain / CC0**, **OSI open
  source**, or **Creative Commons allowing redistribution**.
- **Every asset file has a row in [`ATTRIBUTION.md`](ATTRIBUTION.md)** (author, source,
  licence), added in the same commit as the file. `cargo xtask assets` fails otherwise.
- Never bundle proprietary fonts; use metric-compatible open substitutes.
- Sample documents, templates and themes are our own text and colours (`crates/engine/src/sample.rs`).

## Clean room

- {{target}} may be **observed** black-box: run it, use its UI with synthetic documents, take
  screenshots **of its window only**, stored only under `plan/observations/` (gitignored).
- Never read, disassemble or copy anything inside its installation (file *names* only). Never
  commit files it produced. Never copy its wording beyond feature names.
- File formats come from public specifications. Never copy GPL/LGPL/AGPL code from other
  projects; dependencies are permissively licensed (MIT, Apache-2.0, BSD, Zlib, MPL-2.0 at most).

## Architecture

| Layer | Crate | Job |
|---|---|---|
| L0 | `geom` | units, measurements, pure helpers |
| L1 | `model` | the document model and its edit primitives |
| L2 | `formats` | file formats (and later: layout, algorithms) |
| L3 | — | rendering and export back ends (raster, PDF) |
| L4 | `engine` | Session, undo, **command registry**, feature catalog, I/O dispatch |
| L5 | `agent` | control channel and MCP server |
| L6 | `ui` | the user interface (swappable) |
| apps | `apps/{{app}}`, `apps/{{app}}-cli` | binaries |

- **Everything is a command.** User-visible behaviour = a `CommandSpec` in
  `crates/engine/src/cmd/*.rs` (id, label, location, shortcut, params doc, example, `enabled`,
  `run`) + tests. Menus, toolbar, shortcuts, command palette, CLI, control channel and MCP all
  dispatch by id through `Session::run`. Programmatic calls never open dialogs.
- **Parity is measured:** `crates/engine/src/catalog.rs` lists {{target}}'s features with
  command ids. `cargo xtask parity` writes `docs/parity-checklist.md`; `PARITY_FLOOR` only rises.
- **Layering** is enforced by `cargo xtask layers`. Nothing below L6 depends on a UI toolkit.
  The UI is thin: it reads `Session` state and runs commands; colours come from theme tokens.
- **Only `engine::io` touches the file system** (tested), under the session's `FileAccess`.
- **Rust only** (no handwritten JS/TS). **Never break wasm** (`cargo xtask wasm`).
- New dependency: pure Rust, permissive licence, actively maintained; say why in the PR.

## Quality gates

Before every commit: `cargo xtask ci` (fmt, clippy -D warnings, tests, assets, layers, docs,
parity, wasm). Commit after every arc of work that builds, with a task id in the message
(`M2.3: italic`, `G4: atomic save on Windows`). Never commit with a failing gate; never skip a
gate in CI.

## Behaviour follows {{target}}

Keyboard, mouse and editing behaviour follow {{target}}'s observed behaviour in
[`docs/behavior-parity.md`](docs/behavior-parity.md), pinned by
`crates/engine/src/tests_behavior.rs` (keys go through the same commands as the keyboard).
Change behaviour, doc and test together.

## Running and looking at the app

- `cargo run -p {{app}}-cli -- run --sample --cmd document.inspect`
- `cargo run -p {{app}}-cli -- serve --control 7981`, then JSON lines on `127.0.0.1:7981` with
  the key from `<profile>/control-key.local-7981` (see [`docs/control-protocol.md`](docs/control-protocol.md)).
- MCP: `{{app}}-cli mcp` (see [`docs/mcp.md`](docs/mcp.md)).
- **For UI work, look at the result** (headless screenshot) and compare with {{target}} side by side.
- Parallel agents: one `CARGO_TARGET_DIR` per agent; edit only the crates you own.

## Autonomous protocol

1. Pick the top task of `plan/STATUS.md` (or the top unblocked gap of `docs/gaps.md`).
2. Observe the reference behaviour if needed; write what you observed (behaviour doc row).
3. Write the test first when the behaviour is known; then the command; then the UI binding.
4. `cargo xtask ci`; commit with the task id.
5. Update the docs: the gap, the parity doc, the progress log in `ROADMAP.md`, each touched
   doc's status line and revision history; regenerate `docs/parity-checklist.md`.
6. Update `plan/STATUS.md` (done, next, blockers). Continue with the next task.

## Decisions that belong to the owner

Licensing, publishing and releases, pushing to new remotes, secrets and signing keys, spending
money, adding a network service or telemetry, accepting a non-permissive dependency, removing a
feature users have, and anything irreversible. Everything else: decide, write the reason in the
commit or the PR, and go on.
````

<!-- file: CLAUDE.md -->
````markdown
# {{App}} — instructions for agents

Read [`AGENTS.md`](AGENTS.md): it is the single source of these instructions (this file exists
for tools that look for `CLAUDE.md`). Keep the two from diverging: change `AGENTS.md` only.
````

<!-- file: README.md -->
````markdown
# {{App}}

**A fast, open-source, clean-room application in pure Rust, with the workflow of {{target}}.**

> Stage: **pre-alpha** · [Roadmap](ROADMAP.md) · [Where we fall short](docs/gaps.md) ·
> [Feature checklist](docs/parity-checklist.md)

## Why {{App}}

- **Familiar.** The menus, shortcuts and behaviour of {{target}}, observed and pinned by tests.
- **Your files.** Open formats from public specifications.
- **Fast.** Budgets measured in milliseconds, kept by benchmarks.
- **Everywhere.** One Rust codebase for macOS, Windows, Linux and the web.
- **Built for agents.** Every action is a command with an id: the same commands drive the UI,
  the shortcuts, the command palette, a CLI, a JSON control channel and an MCP server.
- **Never loses your work.** No panic paths, atomic saves, a guard that restores the document.
- **Open.** MIT OR Apache-2.0; every asset original or openly licensed ([ATTRIBUTION.md](ATTRIBUTION.md)).

## Quick start

```sh
cargo run -p {{app}}-cli -- run --sample --cmd document.inspect
cargo run -p {{app}}-cli -- convert notes.txt notes.{{app}}
```

## For agents

```sh
claude mcp add {{app}} -- {{app}}-cli mcp --read-root ~/work --write-root ~/work/out
```

Tools: `list_commands`, `execute`, `batch`, `get_text`, `inspect_document`, `open_document`,
`save_document`. See [docs/mcp.md](docs/mcp.md) and [docs/control-protocol.md](docs/control-protocol.md).

## Architecture

See [docs/architecture.md](docs/architecture.md). `cargo xtask ci` runs formatting, clippy,
tests, asset attribution, layering, docs, parity and wasm checks. Contributor and agent
instructions: [AGENTS.md](AGENTS.md).

## Licence

Dual-licensed under MIT or Apache-2.0, at your option. Assets keep their own open licences,
listed in [ATTRIBUTION.md](ATTRIBUTION.md).

<sub>{{target}} is a trademark of its owner. {{App}} is an independent project, not affiliated
with or endorsed by it; the name is used only to describe the workflow {{App}} is compatible with.</sub>
````

<!-- file: ROADMAP.md -->
````markdown
# {{App}} roadmap

**Stage: pre-alpha** · next: alpha (the core workflows of [the alpha gate](docs/roadmap.md#alpha-gate-core-workflows) end to end)

> **Last reviewed:** {{date}} · **Last updated:** {{date}} · **Change:** major (first version, from the Forge templates) · **Target:** {{target}}

{{App}} aims for complete parity with {{target}}, then goes further on speed, openness and
agent control. This page is the summary; the assessment is
[`docs/target-app-parity.md`](docs/target-app-parity.md), the work list is
[`docs/gaps.md`](docs/gaps.md), and milestones and the current focus are in
[`docs/roadmap.md`](docs/roadmap.md).

## Headline numbers ({{date}})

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
| Agent control | beyond {{target}} | — | [mcp.md](docs/mcp.md) |

## Progress log

| Date | What landed |
|---|---|
| {{date}} | Skeleton from the Forge templates: layered workspace, command registry with undo and rollback, catalog, CLI, control channel, MCP, xtask gates |

## Revision history

| Date | Change | Summary |
|---|---|---|
| {{date}} | major | First version |
````

<!-- file: docs/architecture.md -->
````markdown
# {{App}} architecture

> **Last reviewed:** {{date}} · **Last updated:** {{date}} · **Change:** major (first version) · **Target:** {{target}}

How {{App}} is built today. Rules for working in the code are in [`AGENTS.md`](../AGENTS.md).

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
| apps | `{{app}}-cli` | `commands`, `run`, `convert`, `inspect`, `parity`, `mcp`, `serve` |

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
| {{date}} | major | First version |
````

<!-- file: docs/target-app-parity.md -->
````markdown
# {{App}} parity with {{target}}

> **Last reviewed:** {{date}} · **Last updated:** {{date}} · **Change:** major (first version) · **Target:** {{target}}

The authoritative assessment of how close {{App}} is to {{target}}. [`ROADMAP.md`](../ROADMAP.md)
summarizes it; [`gaps.md`](gaps.md) itemizes every shortfall; the generated catalog coverage is
[`parity-checklist.md`](parity-checklist.md).

## Method

- **What we measure against:** {{target}} (exact version, platform, how the version was read).
- **How:** black-box observation only (AGENTS.md § Clean room): its UI with synthetic documents,
  its public documentation, file *listings* of its installation. Observations live in
  `plan/observations/` (local, never committed).
- **Measured numbers** come from tools (`cargo xtask parity`, `cargo xtask stats`, benchmarks).
- **Estimated numbers** are depth × weight sums over the tables below; each row says its evidence.
- **Hours** are agent wall-clock, calibrated on this repo's merged work (lines and hours per PR).

## Feature areas

Percent is depth and fidelity against {{target}}, not presence. Weight is the estimated share of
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
stability on real machines, exchanging files with {{target}} users, interaction fidelity.

## Revision history

| Date | Change | Summary |
|---|---|---|
| {{date}} | major | First version |
````

<!-- file: docs/gaps.md -->
````markdown
# Where {{App}} falls short of {{target}}

> **Last reviewed:** {{date}} · **Last updated:** {{date}} · **Change:** major (first version) · **Target:** {{target}}

The work list. One entry per shortfall, ranked by how much it stops a {{target}} user from
switching (**B** = blocks the next stage). Each says what's missing, the evidence, who it hurts,
an agent wall-clock estimate, and which parity document tracks it. Agents: pick from the top,
check open PRs first, and update this file and the parity doc when a gap closes.

## Ranked

| # | Gap | B | Evidence | Impact | Hours | Doc |
|---|---|---|---|---|---|---|
| 1 | **No graphical interface yet** | B | no `ui` crate | everyone | ? | [ui-parity.md](ui-parity.md) |
| 2 | **Clipboard** (cut, copy, paste) | B | [parity-checklist.md](parity-checklist.md) | everyone | ? | [behavior-parity.md](behavior-parity.md) |
| 3 | **Find and replace** | B | parity checklist | everyone | ? | [behavior-parity.md](behavior-parity.md) |
| 4 | **{{target}}'s own file format** | B | [file-format-parity.md](file-format-parity.md) | everyone exchanging files | ? | [file-format-parity.md](file-format-parity.md) |

## By kind

- **Feature gaps:** #2, #3
- **UI gaps:** #1
- **File-format gaps:** #4

## Revision history

| Date | Change | Summary |
|---|---|---|
| {{date}} | major | First version |
````

<!-- file: docs/roadmap.md -->
````markdown
# {{App}} roadmap: milestones and what's next

> **Last reviewed:** {{date}} · **Last updated:** {{date}} · **Change:** major (first version) · **Target:** {{target}}

Forward-looking plan. The summary is [`ROADMAP.md`](../ROADMAP.md); the ranked work list is
[`gaps.md`](gaps.md); the numbers are in [`target-app-parity.md`](target-app-parity.md).

## Current focus

1. M0: vertical slice — model, engine, CLI, MCP, then a first window that types and saves.
2. Fill `crates/engine/src/catalog.rs` with {{target}}'s full feature list (observation pass).

## Alpha gate (core workflows)

What a typical {{target}} user does every day, checked end to end on the main platform,
including save and reopen. Alpha when every row passes (partial = rough but completes).

| Core workflow | Works end to end? | Evidence | Hours to pass |
|---|---|---|---|
| Create, edit, save and reopen a document | no | | ? |
| Open a file someone sent, edit it, send it back | no | | ? |
| (your domain's core workflows) | no | | ? |

## Milestones

| # | Milestone | State | Remaining |
|---|---|---|---|
| M0 | Skeleton and vertical slice | in progress | ? |
| M1 | Native file format and {{target}}'s format | not started | ? |
| M2 | (first menu / area of {{target}}) | not started | ? |

## Revision history

| Date | Change | Summary |
|---|---|---|
| {{date}} | major | First version |
````

<!-- file: docs/behavior-parity.md -->
````markdown
# Behaviour parity with {{target}}

> **Last reviewed:** {{date}} · **Last updated:** {{date}} · **Change:** major (first version) · **Target:** {{target}}

What {{target}} does, observed black-box (the same input given to {{target}} and to {{App}},
results read back) and pinned by tests in `crates/engine/src/tests_behavior.rs`. When behaviour
changes, change it here and in the tests together. A row without a test is a wish, not parity.

## Editing

| Input | {{target}}'s result | Test |
|---|---|---|
| Enter at the end of a heading | the new paragraph is Normal | `enter_at_the_end_of_a_heading_starts_a_normal_paragraph` |
| Enter inside a heading | both halves stay headings | `enter_inside_a_heading_splits_it_into_two_headings` |
| Backspace at a paragraph start | joins it to the previous paragraph | `backspace_at_the_start_of_a_paragraph_joins_it_to_the_previous_one` |
| Type over a selection, then Undo | the selection comes back, still selected | `typing_over_a_selection_replaces_it_and_undo_brings_it_back_selected` |
| Left with a selection | the caret goes to the selection's start | `left_with_a_selection_collapses_to_its_start` |

## Known differences

Where {{App}} deliberately differs from {{target}}, and why.

## Revision history

| Date | Change | Summary |
|---|---|---|
| {{date}} | major | First version |
````

<!-- file: docs/file-format-parity.md -->
````markdown
# File-format parity

> **Last reviewed:** {{date}} · **Last updated:** {{date}} · **Change:** major (first version) · **Target:** {{target}}

Every format {{target}} reads or writes, and where {{App}} stands. Formats are implemented
from public specifications only. ✅ done · 🟡 partial · ❌ missing.

| Format | Read | Write | Round trip | Spec | Notes |
|---|---|---|---|---|---|
| Native (`.{{app}}`, JSON) | ✅ | ✅ | lossless | this repo | |
| Plain text (`.txt`) | ✅ | ✅ | lossy | — | formatting lost (warned) |
| {{target}}'s format | ❌ | ❌ | | public spec: … | gap #4 |

## Save-path guarantees

Saves write a temporary sibling created exclusively, sync it, then rename it over the
destination: an error before the rename leaves the original untouched.

## Revision history

| Date | Change | Summary |
|---|---|---|
| {{date}} | major | First version |
````

<!-- file: docs/ui-parity.md -->
````markdown
# UI parity

> **Last reviewed:** {{date}} · **Last updated:** {{date}} · **Change:** major (first version) · **Target:** {{target}}

The interface of {{target}} (menus, toolbars, panels, dialogs, shortcuts), compared with
{{App}}'s. Compared side by side with headless screenshots; never with copied assets.

| Element | {{target}} | {{App}} | State |
|---|---|---|---|
| Main window layout | | | ❌ |
| Shortcuts | | `CommandSpec::shortcut` | 🟡 |
| Command palette | | | ❌ |

## Revision history

| Date | Change | Summary |
|---|---|---|
| {{date}} | major | First version |
````

<!-- file: docs/control-protocol.md -->
````markdown
# Control protocol

> **Last reviewed:** {{date}} · **Last updated:** {{date}} · **Change:** major (first version) · **Target:** {{target}}

Start a control channel: `{{app}}-cli serve --control 7981` (headless) or the desktop app with
`--control 7981`. It listens on `127.0.0.1` only. Send one JSON object per line with the key;
each gets one reply line:

```json
{"id": 1, "key": "…", "method": "engine.execute", "params": {"command": "text.insert", "params": {"text": "Hello"}}}
{"id": 1, "ok": true, "result": {"caret": {"block": 0, "off": 5}}}
```

Errors come back as `{"id": …, "ok": false, "error": "message"}`. A failed command leaves the
document unchanged.

## Keys

The server writes a random 256-bit key (hex) to `<profile>/control-key.local-<port>` (mode
0600 on Unix) and removes it on exit. `<profile>` is `{{APP}}_PROFILE_DIR` if set, else
`~/.config/{{app}}` (Linux), `~/Library/Application Support/{{App}}` (macOS),
`%APPDATA%\{{App}}` (Windows). Send it as `"key"` with every request, or once with
`{"method": "auth", "key": "…"}`. A wrong key, invalid JSON or a line over 1 MiB closes the
connection; a connection must authenticate within 30 s.

## Methods

| Method | Params | Result |
|---|---|---|
| `engine.execute` | `command`, `params` | the command's result |
| `engine.batch` | `steps: [{command, params}]` | the results; stops at the first error |
| `engine.commands` | — | every command: id, label, location, shortcut, params, example |
| `engine.parity` | — | catalog coverage |
| `document.inspect` | — | blocks, selection, undo list |

Any other method name is a command id: `{"method": "format.bold"}` works.

## Revision history

| Date | Change | Summary |
|---|---|---|
| {{date}} | major | First version |
````

<!-- file: docs/mcp.md -->
````markdown
# MCP server

> **Last reviewed:** {{date}} · **Last updated:** {{date}} · **Change:** major (first version) · **Target:** {{target}}

{{App}} speaks the Model Context Protocol over stdio, so agents can create and edit documents.

```sh
{{app}}-cli mcp                                             # headless session
{{app}}-cli mcp --read-root ~/work --write-root ~/work/out  # confined
claude mcp add {{app}} -- {{app}}-cli mcp
```

## Tools

| Tool | Does |
|---|---|
| `list_commands` | every command with its params and an example |
| `execute` | one command (`command`, `params`) |
| `batch` | several commands; stops at the first error and names the step |
| `get_text`, `inspect_document` | read the document to check the work |
| `open_document`, `save_document` | files, inside the roots when confined |

## Confining file access

With `--read-root` / `--write-root`, every file a command reads must lie inside the read root
and every file it writes inside the write root (paths made absolute and links followed first).
A root left out grants none of its access. A refused path is an ordinary tool error the agent
can read and correct.

## Naming the agent

`--author "Agent (copyedit)"` records the agent's name on its changes so reviewers can tell
them from people's.

## Revision history

| Date | Change | Summary |
|---|---|---|
| {{date}} | major | First version |
````

<!-- file: ATTRIBUTION.md -->
````markdown
# Attribution

Every asset file in this repository (images, icons, fonts, sounds, sample files…) has one row
here: its path in backticks, its author, where it comes from, and its licence. `cargo xtask
assets` fails when a file is missing. Add the row in the same commit as the file.

Allowed: original work (prefer drawing in code), public domain / CC0, OSI open-source licences,
Creative Commons licences that allow redistribution. Never anything taken from {{target}} or any
other proprietary product.

| File | Author | Source | Licence |
|---|---|---|---|
````

<!-- file: plan/STATUS.md -->
````markdown
# Status (local, gitignored)

**Milestone:** M0 — skeleton and vertical slice
**Next task:** M0.2 — fill the catalog from an observation pass of {{target}}
**Blockers:** none

## Done

- {{date}} M0.1 skeleton from the Forge templates; `cargo xtask ci` green

## Notes for the next session

- (what you were doing, what you learned, what to check first)
````

<!-- file: plan/execution-plan.md -->
````markdown
# Execution plan (local, gitignored)

Task ids are `M<milestone>.<n>`; commits carry them. Each task: goal, acceptance test, files,
estimate. Keep tasks small enough to finish and commit in one session.

## M0 — skeleton and vertical slice

| Id | Task | Acceptance | Estimate |
|---|---|---|---|
| M0.1 | Scaffold from the templates | `cargo xtask ci` green | 1 h |
| M0.2 | Observation pass: every menu item of {{target}} in `catalog.rs` | catalog complete, `PARITY_FLOOR` set | 2–4 h |
| M0.3 | Replace the sample model by the domain model | model tests + proptest green | ? |
| M0.4 | First window (L6) that types, undoes and saves through commands | headless screenshot | ? |

## Protocol (§5)

See AGENTS.md § Autonomous protocol. When a decision belongs to the owner, write it under
"Questions for the owner" below, take the reversible default, and continue with another task.

## Questions for the owner

- Licence (default kept: MIT OR Apache-2.0).
````
