# Pyrite — instructions for agents

Pyrite is a clean-room, open-source, Rust-native application targeting parity with
Obsidian 1.15.1 (the target, `engine::catalog::TARGET`; 1.8.10 until 2026-11-20) — and going further on speed, openness and agent control. It runs natively on
macOS, Windows and Linux, and on the web via WASM.

## Start every session here

1. Read [`ROADMAP.md`](ROADMAP.md) (stage, what's next), then the open files of `bugs/` (the owner's own folder: see « Bugs » below) and the top of [`docs/gaps.md`](docs/gaps.md).
2. Work autonomously (protocol below). Stop and ask only for decisions that belong to the owner.

## Never crash

People trust Pyrite with their work; a crash loses it. **This outranks feature work**: never
ship a feature through a panic path, and fix a crash before building on top of it.

- **No panics in non-test code:** no `unwrap()`, `expect()`, `panic!`, `unreachable!`, `todo!`,
  `unimplemented!`, no indexing `v[i]` / slicing `s[a..b]`; no `unsafe` (`unsafe_code = "deny"`; the exceptions, Android's entry point, and the activity handed to Java and the keyboard's function registered with it (`java.rs`), iOS's keyboard and share sheet, glibc's `malloc_trim` (`crates/embed/src/memory.rs`), and the pseudo-terminal's registration passed on (`crates/terminal/src/last_words.rs`), are checked by `cargo xtask layers`, `UNSAFE_ALLOWED`).
- **Errors are `Result<T, E>`** through the crate's error type and `?`. An unfinished feature
  returns an error or is disabled (`enabled` gives the reason); it never panics.
- **Input-derived numbers are hostile** (files, command params, control/MCP requests): `get()`
  instead of `[i]`, slice strings only at char boundaries, checked/saturating arithmetic, clamp
  sizes, cap allocations (`MAX_*` constants), bound recursion and loops.
- **Last-resort guard:** `Session::run` turns an escaped panic into an error and restores the
  document. It's a safety net, not a licence. Never set `panic = "abort"`.
- **Prove it:** every crash fix lands with a regression test.
  `crates/engine/src/tests.rs::hostile_params_never_panic` (and `…_per_schema_…`) runs every
  command with junk params — keep it green.
- The root `Cargo.toml` denies these for every crate (`[workspace.lints.clippy]`); each crate's
  manifest takes them with `[lints] workspace = true` (`cargo xtask layers` checks). Tests may
  unwrap (`clippy.toml`).

## Code quality: the best possible, and clear

Pyrite is meant to reach many people and to last (owner's rule, 2026-11-04). Its code must be of the best quality you can give it while staying clear: someone new to it should understand a function by reading it once.

- **The right design, not the first patch that works.** Fix the cause, not the symptom. A number gets a named constant and the reason for its value. A value computed again and again (at every frame, for every line) is kept until what it depends on changes.
- **Clear before clever.** Short functions named for what they do; types that say what a value is; comments that say *why*, not *what*. No abstraction for a single use, nothing written "in case".
- **Refactoring is often the right call.** When the code you change has grown unclear (a function doing several things, a file too long to follow, the same logic written twice), clean it up as part of the work, in its own commit before or after the change. Keep it to the code your work touches and to what makes it clearer now: don't reshuffle working code for taste, rename across the codebase, or rewrite a module on your own initiative ([`docs/refactoring.md`](docs/refactoring.md) holds the planned refactorings).
- **Say what you traded.** If you settle for a compromise (a simplification, a known limit, a test that checks less than it should), say so in the commit message and in your report, and list it in [`docs/gaps.md`](docs/gaps.md) when it is a gap.
- **The visits of the code follow it.** `docs/code` names and quotes the code for people who discover it, and `cargo xtask docs` fails when a name or an excerpt is gone: correct the page, in both its languages (each has its twin, named in its properties), and read its explanation again, which no check can judge.
- **Say why beside the code, and what guards it.** What a crate offers is documented (`missing_docs`, in the root `Cargo.toml`); a file's head says its job, the reason of its shape, and what must hold with the test that guards it. `cargo xtask docs` fails when a comment names a test, a command or a function that is gone (`xtask/src/comments.rs`); when you move a function, take its comment along.
- **Prove that a refactoring changes nothing**: compare what the window paints (`crates/ui/src/tests/prints.rs`) or what the engine answers (`crates/engine/src/answers.rs`) before and after; how is at the top of each. A function stays under 100 lines (`clippy::too_many_lines`); a longer one is a table and says so.
- **Prove it before saying it.** A change is done when a test fails without it and passes with it, and, for the window, when a screenshot shows it (see *Running and looking at the app*). Report only what you checked.

## Assets: nothing from Obsidian or any proprietary product

**Non-negotiable.** Breaking it is the worst mistake you can make in this repo.

- Never copy, trace, screenshot-crop or recreate icons, images, templates, themes, fonts,
  cursors, sounds or any other asset from Obsidian or any other proprietary product. Not even
  "temporarily".
- Every asset is **original** (prefer drawing it in code), **public domain / CC0**, **OSI open
  source**, or **Creative Commons allowing redistribution**.
- **Every asset file has a row in [`ATTRIBUTION.md`](ATTRIBUTION.md)** (author, source,
  licence), added in the same commit as the file. `cargo xtask assets` fails otherwise.
- Never bundle proprietary fonts; use metric-compatible open substitutes.
- Sample documents, templates and themes are our own text and colours (`crates/engine/src/sample.rs`).

## Clean room

- Obsidian may be **observed** black-box: run it, use its UI with synthetic documents, ask the running app what its palette shows (commands, keys), take screenshots **of its window only**, stored only under `plan/observations/` (gitignored). Run it without network, on a throwaway vault, with a settings folder of its own (the method: [`docs/obsidian-inventory.md`](docs/obsidian-inventory.md) § Method); never touch the owner's own Obsidian, which may be running.
- Never read, disassemble or copy anything inside its installation (file *names* only). Never
  commit files it produced. Never copy its wording beyond feature names.
- File formats come from public specifications. Never copy GPL/LGPL/AGPL code from other
  projects; dependencies are permissively licensed (MIT, Apache-2.0, BSD, Zlib, MPL-2.0 at most).

## Architecture

| Layer | Crate | Job |
|---|---|---|
| L0 | `geom`, `i18n` | units, measurements, pure helpers; the user's language (catalogs, lookups) |
| L1 | `model` | document (blocks = Markdown source lines), positions, vault paths, edit primitives, line classification |
| L2 | `formats`, `style`, `math`, `mermaid` | Markdown (CommonMark/GFM), wikilinks `[[...]]`, YAML frontmatter; CSS themes on a style tree; a small TeX; Mermaid's diagrams without a browser (both re-exported by `render`) |
| L2 | `atlas` | the map of subjects: texts laid out by what they say, in named regions with coasts ([`docs/semantic-map.md`](docs/semantic-map.md)); no file, no window, no network; the same bits everywhere |
| L2 | `embed` | texts turned into vectors by a small language model, for that map: a model's files in, numbers out; the only crate that knows `candle` and `tokenizers`; no file, no window, no network; not built for the web (`NATIVE_ONLY`) |
| L2 | `terminal` | a terminal: the program it runs in a pseudo-terminal, xterm's emulation (over `alacritty_terminal`), its screen read out for a window; not built for the web (`NATIVE_ONLY`) |
| L3 | `render` | Markdown lines to styled runs (inline syntax, Live Preview); later export back ends |
| L4 | `engine` | Session, vault index (link graph), undo, **command registry**, appearance, catalog, safe I/O |
| L4 | `harness` | the AI assistant's conversation (a long one summed up for the model), its permissions, the changes proposed, and the port (`Agent`) its engine fits; knows neither Pyrite nor Rig |
| L5 | `agent` | control channel and MCP server |
| L5 | `assistant`, `harness-rig` | what the assistant can do in Pyrite: its tools, its dream, its door to editors (`pyrite-cli acp`); its engine, **the only crate that knows Rig**, named by the apps alone ([`docs/harness`](docs/harness/README.md)) |
| L6 | `ui` | user interface (egui: rendered editor, file explorer, backlinks, palette, Quick Switcher) |
| apps | `apps/pyrite`, `apps/pyrite-cli` | binaries |

- **Everything is a command.** User-visible behaviour = a `CommandSpec` in
  `crates/engine/src/cmd/*.rs` (id, label, location, shortcut, typed params (`params!`),
  example, `enabled`, `run`) + tests. Menus, toolbar, shortcuts, command palette, CLI, control channel and MCP all
  dispatch by id through `Session::run`. Programmatic calls never open dialogs. What the window
  does around a command (a view it opens, a dialog it asks with, the clipboard) is declared on it,
  `.shows(Shows::…)` (`engine::shows`), never matched on its id in `pyrite-ui`; the window runs
  every command through `App::run_with`, which applies it. A view's keys (Escape closes the graph, `Mod+1` goes to the first tab) are
  declared on their commands too, `.bindings(…)` (`engine::Binding`), not matched in `ui::keys`.
- **Vault integrity:** notes are plain files in the vault. Pyrite never corrupts or alters notes
  outside explicit user/command edits; saving is always atomic.
- **Model invariants (`pyrite-model`):**
  - A document is a list of independent blocks (`Vec<Block>`), **one per Markdown source line**.
  - A block's `text` is its source line, verbatim (prefix included); `kind` is derived from it
    (`model::line::classify`, `Document::reclassify`), never set as the truth. Saving an unedited
    note writes back the same bytes.
  - `Pos { block, off }` is strictly local: `off` is a byte offset within `block` only.
  - Modifying or re-prefixing block $A$ never shifts or changes offsets in block $B \neq A$.
    Cumulative inter-block offset sums (`(lo..hi).sum()`) are a design error and strictly forbidden.
- **Parity is measured:** `crates/engine/src/catalog.rs` lists the target's features with
  command ids. `cargo xtask parity` writes `docs/parity-checklist.md`. `PARITY_FLOOR` rises as features land; it falls only when the owner widens the objectives (as on 2026-11-09: a wider catalog, a new version; on 2026-11-20: the target moved to 1.15.1; see [`ROADMAP.md`](ROADMAP.md)), never to let a regression through.
- **Layering** is enforced by `cargo xtask layers`. Nothing below L6 depends on a UI toolkit.
  The UI is thin: it reads `Session` state and runs commands; every colour, font and spacing
  comes from the CSS theme (`Session::appearance`, [`docs/theming.md`](docs/theming.md)), never a literal.
- **Only `engine::io` touches the file system** (tested), under the session's `FileAccess`, through `engine::fsys`: the system's, or `engine::memfs` on the web, where `std::fs`, `Path::exists`, `Path::is_absolute`, `std::time::SystemTime::now`, `std::process::id` and `std::env::temp_dir` fail or panic: go through `fsys` and `clock::system_now`. A settings file is read and written with `io::read_json` / `io::write_json` only: one that Pyrite can't read is the user's, set aside as `NAME.unreadable.json` before Pyrite writes it again, never overwritten. A secret (an API key) goes through `io::write_secret`, in a file of its own that only the user can read; it is never logged, answered or shown.
- **Few parts go on the network**, each by a decision of the owner's: **`engine::dictionaries`** (2026-11-06), when the user asks, after the window said what it means, or with a command's explicit `acceptNetwork`; **and the chat's assistant** (owner's decision, 2026-12-11), to a server the user named in the settings: after a message they sent, for the list of its models when they add one, or for the dream they asked to begin by itself, a vault at a time (`chat.setDreaming`, 2026-12-24); **and `engine::embeddings`** (owner's decision, 2026-12-24), through its `fetch.rs` alone: a language model downloaded when the user asks, with `acceptNetwork`, and the server they chose to read a vault's notes for the map, which gets their text, after a yes for that vault (`acceptSending`); **and `engine::remote`** (owner's decision, 2026-11-22), the pictures a note takes from the internet, as the vault's setting says. Nothing else does: zero telemetry. Over `ureq` and rustls, whose `ring` holds C and assembly: the one exception to "pure Rust", as no pure-Rust TLS provider is ready.
- **Extensions**: the owner scheduled them on 2026-12-24. A module of Pyrite's own (`crates/modules`) speaks to it only through the contract (`crates/extend`), is written from the plugin's published documentation and never from its code, and is off by default unless it only shows what a vault already holds. External extensions and the Obsidian plugin bridge wait: their open decisions belong to the owner ([`docs/extensions.md`](docs/extensions.md)).
- **Rust only** (no handwritten JS/TS). **Never break wasm** (`cargo xtask wasm`).
- New dependency: pure Rust, permissive licence, actively maintained; say why in the commit.

## Quality gates

Before every commit: `cargo xtask ci` (fmt, clippy -D warnings, tests, assets, layers, docs,
i18n, parity, wasm). Commit after every arc of work that builds, with a task id in the message
(`M2.3: italic`, `G4: atomic save on Windows`). Never commit with a failing gate; never skip a
gate. No hosted CI runs them: this command is the only check.

**Performance** is measured, not guessed: `cargo xtask bench` (colossal generated data; the
engine's commands and the window's frames, 16 ms a frame) before and after touching a hot
path; the results and what to optimize next are in [`docs/performance.md`](docs/performance.md).
A view never does work proportional to the vault or the note at every frame: it works on what
is in view, and keeps the rest until it changes.

## Writing Markdown

Pyrite, like Obsidian, shows each line break as a new line (owner's rule, 2026-11-03). In the Markdown you write (docs, notes, bug files; commit messages aside), never wrap a paragraph across lines: write it on one line, however long, and separate paragraphs with a blank line. Lists, tables and code keep their lines. Older files are still wrapped; rewrap a paragraph when you change it.

## Text in the user's language (i18n)

Pyrite speaks 52 languages (owner's requests: 2026-11-03, in three steps: French; Spanish, Portuguese, German, Italian; then every European language and the main Asian ones whose script egui draws; 2026-11-20: Arabic and Hebrew; `pyrite_i18n::Lang` lists them). Arabic and Hebrew go right to left: egui shapes text but doesn't reorder it, so the window puts every text it paints in its order by Unicode's bidirectional algorithm (`ui::bidi`), and the editor lays out its lines that way, its caret, clicks and selection following; a line takes the direction of its first strong character, a line without one the direction of the line before (Obsidian 1.15.1, observed; `Document::direction`), and a right-to-left line's box is turned (`ComputedStyle::mirrored`); Settings › Editor › Right-to-left turns the note's properties; in Arabic or Hebrew the whole window is mirrored as in Obsidian (`ui::mirror`: the panels change sides, rows go from the right, the theme's boxes outside a note are turned): a new piece of the window placed by hand uses `mirror::window()` and turns its places, one laid out by egui gets it from `ui.horizontal` under `mirror::from_right`. Noto Sans Arabic is bundled (Liberation draws Hebrew). Persian, Urdu and the scripts that need more than egui's shaping (Devanagari, Bengali, Tamil, Thai…) wait. Chinese, Japanese, Korean, Armenian and Georgian use the system's font (`engine::io::script_font`, `PYRITE_FONT_DIRS` adds folders). The code's text is English; each other language is a gettext catalog, `crates/i18n/locales/<code>.po`, keyed by that English text. Every text a person reads in the window or the command line goes through `pyrite_i18n` at the place it is shown: `tr("…")`, `trc("context", "…")` when one English word has two meanings, `trn("{n} row", "{n} rows", n)` for a count, then `fill(…, &[("name", &value)])` for its `{placeholders}` (never `format!` a sentence to translate). A note's name, a path, a vault's text are never translated. Command ids, JSON results, MCP and the control channel stay English: agents read stable text (the language is per thread; theirs is English). Add each new text's entry to every catalog in the same commit, in each language's typography (French: a no-break space before `:` `?` `!` `;` and « guillemets »; German „…“; Spanish and Italian «…»; Portuguese “…”; Arabic «…» and its own ، ؛ ؟; Hebrew "…"), with the language's number of plural forms (`Lang::plural_forms`); the command lines' help is translated in the first five only; `cargo xtask i18n` (part of `ci`), the engine's `every_text_the_window_shows_is_translated` and `pyrite_i18n`'s `every_catalog_has_the_french_ones_entries` check it. The gate reads only texts written as `tr("…")`: a text given to a helper that translates it (a label in a list, a description) escapes it, so give helpers translated text (`panels::hint(…, tr("…"))`, `menu::command_shown`), and the UI's `the_window_in_french_lacks_no_translation` walks the window with `pyrite_i18n::record_misses` to catch the rest. The language: Settings › General › Language (`app.setLanguage`, saved for the user in the cache folder), `PYRITE_LANG`, else the system's.

## Bugs

The owner files bugs in `bugs/`, preferably one Markdown file per bug, following `bugs/README.md` (the rules are there; read them). The folder is the owner's and private: git ignores it, it is never published, and nothing outside it names its files. The folder may be open as a vault in Pyrite (its `.pyrite/` and `.trash/` are ignored). The owner's text is precious: never change or delete it, and never delete a bug file. An agent only adds: the **État :** line at the top of the file, and, once a bug is fixed (with a regression test, the cause and the test in the commit message), a rename to a `CORRIGÉ_` prefix and a `# CORRIGÉ` section at the end with the fix's commit message copied in. A file holding several bugs is renamed only once all are fixed; until then its **État :** line says which are. Stage files by path, and never force git to add a file of `bugs/`.

## Behaviour follows Obsidian

Keyboard, mouse and editing behaviour follow Obsidian's observed behaviour (the target, 1.15.1; what was observed before 2026-11-20 was observed on 1.8.10) in
[`docs/behavior-parity.md`](docs/behavior-parity.md), pinned by
`crates/engine/src/tests_behavior/` (by theme: editing, links, vault, views, workspace; keys go through the same commands as the keyboard).
Change behaviour, doc and test together.

**Pyrite's keys stay Pyrite's** (owner's decision, 2026-11-20): where Obsidian's default keys differ from Pyrite's (Mod+K, Mod+L, Mod+D, Alt+Enter, Mod+Enter…), Pyrite keeps its own. A new command gets keys in line with the shortcuts Pyrite already has, proposed to the owner in the report, never Obsidian's by default. A setting that takes Obsidian's keys may come later; it is not scheduled.

**Keyboard alone:** Pyrite can be used without the mouse (owner's rule). Every dialog opens
with its default button focused (Enter takes it, Tab moves, Escape cancels); every panel and
view is reachable by a command with a shortcut or from the palette.

Wikilinks `[[target]]`, frontmatter properties, tags, note splitting, and command palette
behave predictably and match Obsidian conventions.

## Running and looking at the app

- `cargo run -p pyrite-cli -- run --sample --cmd document.inspect`
- `cargo run -p pyrite-cli -- serve --control 7981`, then JSON lines on `127.0.0.1:7981` with
  the key from `<profile>/control-key.local-7981` (see [`docs/control-protocol.md`](docs/control-protocol.md)).
- MCP: `pyrite-cli mcp` (see [`docs/mcp.md`](docs/mcp.md)).
- Desktop UI: `cargo run -p pyrite`
- Web app: `cd apps/pyrite-web && trunk serve` (`trunk build --release` for the files to host).
- Packages: `cargo xtask package` ([docs/packaging.md](docs/packaging.md)); GitHub runs it in `.github/workflows/release.yml` on a `v*` tag (a draft release: publishing is the owner's call). `.github/workflows/ci.yml` runs `cargo xtask ci` and the tests on every packaged system: keep both in step with the gate.
- **For UI work, look at the result** (headless screenshot) and compare with Obsidian side by side.
- Parallel agents: one `CARGO_TARGET_DIR` per agent; edit only the crates you own.

## Autonomous protocol

1. Pick the owner's open bugs first, then the top unblocked gap of `docs/gaps.md`.
2. Observe the reference behaviour if needed; write what you observed (behaviour doc row).
3. Write the test first when the behaviour is known; then the command; then the UI binding.
4. **Clean diagnostics before coding:** On test failure, state exact `(expected, actual)` and the
   invariant broken. Never patch blindly.
5. **Two-failure rule (Stop & Reset):** If a fix or test fails twice consecutively, stop stacking
   patches. Revert the function to its clean state (`git checkout`), re-verify the data invariants
   in 2 lines of thought, and write the minimal correct implementation from scratch.
6. **Workspace hygiene:** Work strictly in-tree. Never create `.bak` copies, scratch dumps in `/tmp`
   or external workarounds. Remove temporary debug statements before CI.
7. Update the docs: the gap, the parity doc, a line in `CHANGELOG.md`, each touched doc's status
   line; regenerate `docs/parity-checklist.md`. What the future user guide must tell people
   (a desktop's key that gets in the way, a rule of Pyrite's own) goes in
   [`docs/user-guide-notes.md`](docs/user-guide-notes.md).
8. `cargo xtask ci`; commit with the task id. Continue with the next task.

## Decisions that belong to the owner

Licensing (validated: MIT), publishing and releases, pushing to new remotes (validated: local only for now),
secrets and signing keys, spending money, adding a network service or telemetry (validated: zero telemetry),
accepting a non-permissive dependency, removing a feature users have, and anything irreversible.
Everything else: decide, write the reason in the commit, and go on.
