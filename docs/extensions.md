# Extensions

> **Last reviewed:** 2026-12-24 · **Last updated:** 2026-12-24 · **Change:** major (the contract, twelve modules, the runtime trial) · **Target:** Obsidian 1.15.1

What an extension of Pyrite is, what is built, what was measured, and what waits for the owner. The first version of this page (2026-10-20) was a design; its part about the Obsidian plugin bridge is kept at [the end](#the-obsidian-plugin-bridge-a-design-not-started), not started.

## The idea

Pyrite aims to do itself what most of the plugins people install do. Two storeys:

1. **Internal modules**, written in Rust, in the binary, turned on one by one in Settings › Extensions. They speak to Pyrite only through a contract, `pyrite_extend`, and can't name the engine: the compiler sees to it.
2. **External extensions**, written by anyone, which speak through the same contract. They are *scripts*, that anyone can open and read, never compiled binaries, and run in a sandbox. Tried, not built ([below](#external-extensions)).

One contract for both keeps it honest: what the modules needed is what the extensions get, and a module can't quietly use a back door.

## The contract

| Crate | Layer | Holds |
|---|---|---|
| `value` | L0 | what a query computes with: numbers, texts, dates, lengths of time (moved out of the engine's bases) |
| `extend` | L3 | the contract: what a module says of itself, what it is given, what it answers |
| `modules` | L3 | Pyrite's own twelve modules |
| `engine::plugins` | L4 | who is on, their commands in the registry, their settings, the vault they see, the events |
| `ui::widgets` | L6 | what they draw, on the screen |

**What a module declares** (`extend::Contributes`), as data, before any of it runs: commands (with their parameters, their key, what they may change), the languages of the code blocks it draws, a property that gives a note a view of its own, views of the side panels, settings, the events it wants to hear, the texts for which it dresses a line, file icons, styles.

**Its commands are commands.** Their ids are `ext.<module>.<name>`, never over one of Pyrite's, nor on its key. They run from the palette, a hotkey, the command line, the control channel and MCP, with their parameters checked and their place in the undo history, because they are in the same registry as the others. A module that is off has nothing there.

**It acts through commands only** (`extend::Host`): `call` runs one of Pyrite's, inside the undo step of the module's own, and a command that says it changes nothing can't call one that does. There is no other way to a file.

**It draws a tree of widgets** (`extend::Widget`): text, Markdown, lists, tasks, tables, a grid of days, a board, buttons, fields. The window paints it in the theme's styles; an agent reads the same tree as JSON with `plugins.draw`. The nodes a theme can style are in [theming.md](theming.md).

**What it remembers, Pyrite keeps**: settings in the vault, `.pyrite/extensions/<module>/data.json`; and what lasts only until Pyrite closes, in memory. A module holds nothing itself, so one serves every window.

**It never makes the window wait.** The vault it sees is read on a thread, then only the notes that changed. A drawing that goes through a large vault is made on a thread too, the last one showing meanwhile, and a long table is laid out some rows a frame. The figures are in [performance.md](performance.md#extensions).

**With none on, nothing changes.** Checked with the two tools made for refactorings (`crates/ui/src/tests/prints.rs`, `crates/engine/src/answers.rs`): all modules off, the engine's answers are the same to the byte, and of 470 pictures of the window only those of the settings differ, by the line « Extensions » in the list of sections.

New commands: `plugins.list`, `plugins.set`, `plugins.draw`; `note.write` (a note's whole text, one undo step) and `note.openAt` (a note at a line). The switch is the core plugins' own, `plugins.setCorePlugin`.

## The modules

Written from the plugins' published documentation, never from their code. *On at first* are those that only show better what a vault already holds: a vault from Obsidian opens as its owner left it, and a vault without such notes looks the same. The others are off until turned on.

| Module | At first | What it does | What it leaves out |
|---|---|---|---|
| **Dataview** | on | `dataview` blocks: `LIST`, `TABLE`, `TASK`, `CALENDAR` with `FROM`, `WHERE`, `SORT`, `GROUP BY`, `FLATTEN`, `LIMIT`; fields written `key:: value`; queries in a line, `` `= this.rating` ``; ticking a task in a list | `dataviewjs` blocks and `` `$= …` `` (JavaScript): they stay code |
| **Tasks** | on | `tasks` blocks with their filters, sorting, grouping, boolean combinations; dates, priorities and recurrence, in emoji or in Dataview's fields; ticking writes the day done and the next recurrence | `filter by function` and the like (JavaScript): the block says which line it left out |
| **Kanban boards** | on | a note with `kanban-plugin` is a board: cards dragged, added, edited, archived, columns with a limit | the plugin's own settings block is kept as it is, not applied; dates in cards show as text |
| **Admonitions** | on | `ad-…` blocks shown as callouts, with their title and folding | types the user defined in the plugin show as a note |
| **Style settings** | off | the settings themes and snippets declare in their CSS (`@settings`), in the right panel | colour formats Pyrite's CSS doesn't have |
| **Calendar** | off | a month in the right panel, the days that have a note, week numbers | weekly notes |
| **Homepage** | off | a note opened with the vault, and by a command | a canvas or a workspace as homepage |
| **Recent files** | off | the last notes opened, in the left panel | — |
| **File icons** | off | an emoji or one of Pyrite's icons before a file or a folder, by its menu or by the `icon` property | the icon packs: an unknown name shows the usual icon |
| **Tag tools** | off | a tag renamed with the tags inside it, or merged with another, in all the notes | — |
| **Templater** | off | templates written for Templater: dates, titles, questions, the caret, includes, properties | `<%* … %>` and anything that computes: said, and left as it is |
| **Quick actions** | off | commands of the user's own: add a line to a note, make a note from a template, run a recorded macro | scripts |

## The runtime trial (X0)

Which engine can run a stranger's script without risk? Tried on 2026-12-24 in a throwaway crate outside the repository, in release, on the owner's computer while it was busy with other builds: read the ratios, not the last digit.

| | Boa 0.22 alone | Boa inside `wasmi` 2.0 | QuickJS (`rquickjs` 0.15), for comparison |
|---|---|---|---|
| Written in | Rust | Rust | C |
| Start the engine, once | — | 15 ms | — |
| Load an extension | 0.2 ms | 3 ms | 0.1 ms |
| Call a command | 7 µs | 196 µs | 2 µs |
| Ask the host something | 0.3 µs | 9 µs | 0.1 µs |
| `fib(24)`, 75,000 calls | 17 ms | 248 ms | 3 ms |
| 20,000 notes given as JSON (9 MB), read | 0.8 s | 11 s | 0.06 s |
| Then a query over them | 36 ms | 0.5 s | 11 ms |
| Added to a binary (stripped) | 11.6 MB | 9.0 MB, of which the engine 6.8 | not measured |

What a hostile script does, 256 MB and some seconds allowed:

| The script | Boa alone | Boa inside `wasmi` | QuickJS |
|---|---|---|---|
| A loop without end | runs on; its loop limit, once set, stops it | stopped | stopped |
| A slow regular expression (`(a+)+$`) | **runs on**, whatever its limits | stopped | stopped |
| Promises that call each other | **runs on** | stopped | not tried with its jobs run |
| An array that grows | **eats all the memory** | stopped | stopped |
| A text doubled forever, `'…'.repeat(2**28)` | **ends the whole program** | stopped | refused |
| 100,000 nested parentheses | **ends the whole program** (stack) | stopped | refused |
| A function that calls itself, deep JSON | refused | refused | refused |

**The answer.** Boa alone is out: a script can end Pyrite, or hold it, and no setting of the engine prevents it, since its limits don't reach inside its own functions. Boa inside `wasmi` can be capped for good, in memory and in time, because every instruction is counted and all the memory is one block with a ceiling; it is pure Rust, and it is the same everywhere, the web build included. It costs some ten to thirty times the speed, which is fine for commands, blocks and events, and not for reading a whole vault: so a script is never given the vault. It asks for the notes it wants, and Pyrite, in Rust, does the choosing. QuickJS is far faster and held its limits here, but it is C: a mistake in it is a mistake in Pyrite's own memory, and AGENTS.md asks for the owner's word before any code that isn't Rust.

## External extensions

Not built: the trial above says which engine could run them.

## What waits for the owner

| Decision | The choices | Recommendation |
|---|---|---|
| The JavaScript engine | Boa inside `wasmi`: pure Rust, held for good, slow. QuickJS: ten to a hundred times faster, in C | Boa inside `wasmi`: a script never needs to be fast if Pyrite does the choosing, and nothing it does can reach Pyrite's memory. The day it is too slow, `wasmtime` on the computer runs the same sandbox faster, for a much larger binary |
| Shipping external extensions at all | not at all; behind a build option, as an experiment; in every version | not before a version or two of the modules in people's hands: they are what most people look for in plugins, and they cost nobody any trust |
| Declaring the contract stable | now; when external extensions ship; later | when they ship, not before: until then it may still change for the better |
| A catalogue on the network | none; a list of addresses to install from by hand; a catalogue in Pyrite | none for now: a file one chooses is enough to try, and a catalogue means deciding what is let in and who answers for it |
| Which modules are on at first | the four that show what a vault already holds (as built); none; more | as built: a vault without such notes sees no difference, and one from Obsidian doesn't look broken |

## The Obsidian plugin bridge (a design, not started)

Running plugins as they were written for Obsidian. The design of 2026-10-20, kept as it was; what changed since: the modules above do much of what it was wanted for, and the trial says its engine should be Boa inside `wasmi` rather than QuickJS. Its estimates (some 330 hours) are not measurements.

### What an Obsidian plugin is

A `main.js` (CommonJS bundle), a `manifest.json` (`id`, `minAppVersion`, `isDesktopOnly`…), an optional `styles.css`. It runs in the reference application's Electron renderer and may use four things:

1. **The public `obsidian` API**: `Plugin`, `App`, `Vault`, `MetadataCache`, `Workspace`, `Modal`, `Setting`, `PluginSettingTab`, `Notice`, `ItemView`, `MarkdownRenderer`, `requestUrl`… Its TypeScript declarations are published under the MIT licence; the bridge reimplements that surface from them (**owner**: confirm this fits the clean-room rules, see below).
2. **A browser DOM and CSS**: `createEl`, `containerEl`, often Svelte or React.
3. **CodeMirror 6** editor extensions (`registerEditorExtension`).
4. **Node.js and private internals** (`fs`, `child_process`, `app.internalPlugins`, monkey-patching).

### Compatibility levels

| Level | The plugin uses | Bridge |
|---|---|---|
| **1** | the `obsidian` API only (commands, vault, metadata, settings, notices, simple modals) | supported |
| **2** | a "reasonable" DOM: lists, buttons, inputs, settings tabs, rendered-Markdown post-processing, code-block processors | supported through the mini-DOM |
| **3** | heavy Svelte/React views, canvas, rich SVG | only with the optional web-engine host (below) |
| **4** | CodeMirror 6 extensions, Node.js, private internals | not supported |

Heuristic for the first target: plugins whose manifest says `"isDesktopOnly": false` run on the reference application's mobile apps, so they don't use Node.js; most of them are level 1 or 2 candidates. The level of each plugin is computed by a static scan of its bundle (imports, `require`, globals used) and confirmed by a smoke test (load, enable, run its commands on a sample vault, unload).

### Architecture

The bridge is a Pyrite extension (`obsidian-bridge`, name **owner**) that bundles:

- **A JavaScript engine compiled to WASM** (QuickJS, as in the Javy project): `main.js` runs inside the bridge's sandbox; no JS engine in the core.
- **The `obsidian` module**: JS shims over the host API. Each call maps to Pyrite commands, for example:

  | Obsidian API | Pyrite |
  |---|---|
  | `this.addCommand({id, name, callback})` | `register-command` (`ext.obsidian-bridge.<plugin>.<id>`) |
  | `app.vault.read(file)` / `modify(file, text)` | `file.read` (to add: read a note without opening it) / a note-level write command (to add; undo, atomic save) |
  | `app.vault.create`, `rename`, `delete`, `trash` | `file.new`, `file.rename`, `file.delete` (to `.trash/`) |
  | `app.metadataCache.getFileCache(file)` | the vault index (links, tags, headings, frontmatter) |
  | `app.workspace.getActiveFile()`, `on('file-open')` | session state, events |
  | `this.registerMarkdownPostProcessor`, `registerMarkdownCodeBlockProcessor` | `render` hooks |
  | `new Notice(text)` | status bar / notification |
  | `new Modal(app)`, `PluginSettingTab`, `Setting` | widget trees (modal, settings tab) |
  | `this.loadData()` / `saveData()` | the bridge's per-plugin `data.json` |
  | `requestUrl` | host HTTP with the `network` capability |
  | `addRibbonIcon`, `addStatusBarItem` | toolbar button, status-bar item |

- **A mini-DOM** (a small DOM implementation in JS; reuse a permissively licensed one, for example linkedom, ISC) whose tree is translated into Pyrite's widget tree, and events back; the plugin's `styles.css` becomes a CSS snippet (selectors targeting the reference application's own DOM won't match: expected, documented).
- **A catalog UI**: the community plugin list, each plugin's level, install (download from its repository's release, an explicit user action), enable, disable, update, remove. Installed plugins live in `<vault>/.pyrite/extensions/obsidian-bridge/plugins/<id>/`.

Optional, later, **owner**: a *web-engine host* capability in the core for level 3 — a webview panel on desktop (system webview, not pure Rust) or a real `iframe` in the web build — exposing the same `obsidian` shims through a message channel. Off by default.

### Open decisions (owner)

1. **JavaScript in the bridge.** AGENTS.md says "Rust only (no handwritten JS/TS)". The shims and the mini-DOM are far simpler in JS. Proposal: an exception scoped to the bridge's own repository; the core stays 100 % Rust.
2. **Clean room.** The bridge is written from the published MIT type declarations and the documentation, and tested against open-source plugins; never from the reference application's code. Plugins relying on private internals stay out of reach by design.
3. **Network.** Fetching the plugin list and plugins is network access: only on an explicit user action, never in the background, no telemetry (validated policy).
4. **Name.** Using the trademark in the extension's id or title (e.g. "pyrite-obsidian") versus a descriptive name with the README's non-affiliation notice ("Obsidian plugin bridge" as a description only).
5. **Web-engine host** for level 3: whether to offer it at all.
6. **Plugin licences.** Pyrite never redistributes plugins; the user installs them from their authors' repositories under their licences. The catalog shows each licence.

### Risks

- **Speed**: QuickJS interpreted inside a WASM interpreter (`wasmi`) is two interpreters deep; heavy plugins (big Dataview queries) may be slow. The prototype measures it; `wasmtime` on desktop is the fallback.
- **API drift**: the reference API evolves; the bridge pins a target version (1.8.10) and tracks `minAppVersion`.
- **Expectations**: users will try their favourite plugin first; the catalog must show the level before installing, and a plugin that fails is disabled with a clear message.
