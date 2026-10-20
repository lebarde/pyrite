# Extensions and the Obsidian plugin bridge (design)

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-20 · **Change:** major (first version) · **Target:** Obsidian 1.8.10

Status: **design, not started.** Nothing here is implemented; the prototype comes when the
extension system is scheduled (see [ROADMAP.md](../ROADMAP.md)). Decisions marked
**owner** are open and belong to the owner ([AGENTS.md](../AGENTS.md)).

## Goals

1. **A native extension system for Pyrite**: sandboxed, portable (desktop and the web build),
   usable without the desktop app (an extension's commands work from the CLI, the control
   channel and MCP), fast enough to be invisible.
2. **An Obsidian plugin bridge built *on* that system, as one extension among others**:
   installing it shows a catalog of Obsidian community plugins; the compatible ones install
   and run in Pyrite. The core never depends on it.
3. Measured compatibility: every plugin gets a level (below) from automated checks, shown
   before installing. Never promise "all plugins".

Non-goals: running plugins that need Node.js, CodeMirror 6 or the reference application's
private internals (see the levels); shipping a browser engine in the core by default.

## Part 1: the Pyrite extension system

### Runtime: WebAssembly components

- Extensions are **WASM components** described by a WIT interface (versioned:
  `pyrite:extension@1`). Any language that targets WASM can write one: Rust, Go,
  AssemblyScript, and JavaScript through an embedded engine (Part 2).
- Engine: **`wasmi`** (pure Rust, permissive, runs inside the wasm32 build too) everywhere;
  **`wasmtime`** (faster, desktop only) as an optional backend behind the same host API.
  Choice per platform at build time. New dependencies are recorded in the PR (AGENTS.md).
- Limits per extension: memory cap, fuel (instruction budget) per call, call timeout. An
  extension that traps or runs out of fuel is stopped and reported; the session is never
  harmed (the never-crash rule extends to extensions: an extension error is a `CmdError`).

### Package and installation

```
<vault>/.pyrite/extensions/<id>/
  manifest.json      id, name, version, author, licence, api version, entry, capabilities
  extension.wasm
  styles.css         optional: a CSS snippet in the cascade (after themes, before user snippets)
  data.json          the extension's own settings (read and written through the host)
```

- Installing copies a package into the vault (from a file, or a URL **the user typed or
  clicked**). Enabling is a separate, explicit step that shows the requested capabilities.
- Extension state lives in the vault like the appearance settings (`.pyrite/`), so a vault
  carries its extensions with it.

### Capabilities (asked in the manifest, granted by the user)

| Capability | Grants |
|---|---|
| `commands` | register commands, run commands |
| `vault.read` | read notes, metadata, the link graph |
| `vault.write` | create, modify, rename, delete notes (through the same commands as the user: undo, atomic save, trash) |
| `ui` | contribute panels, modals, settings tabs, status-bar items, toolbar buttons |
| `render` | post-process rendered lines (add runs, decorations, widgets) |
| `network` | HTTP requests (`requestUrl`), per-host allow-list shown to the user |
| `clipboard` | read/write the session clipboard |

Without a capability the host function returns an access error. Agents' `FileAccess`
confinement applies to extensions too: an extension never gets more than the session has.

### API surface: the existing one

Pyrite's API *is* its command registry. The host interface is small:

- `call(id, params-json) -> result-json`: run any command (subject to capabilities).
- `register-command(spec)`: id (`ext.<extension-id>.<name>`), label, location, shortcut,
  params doc, example; the host calls the extension's `run` export with the params.
- Events (subscriptions): note opened, note modified (debounced), note saved, file created /
  renamed / deleted, vault opened, selection changed, layout changed.
- `render` hook: given a block and its render runs, return extra runs / widgets (the
  equivalent of a Markdown post-processor), plus code-block processors by language
  (```` ```dataview ````).
- UI contributions: a **declarative widget tree** (box, text, button, input, list, table,
  icon, Markdown) with tags and classes from the **style tree vocabulary**
  ([theming.md](theming.md)), so extension UI is themed by the same CSS. Interaction events
  come back as messages. No pixel access, no egui types: the same tree could be rendered by
  the web build or exported.

### Changes the core needs first

1. **Dynamic commands**: `CommandSpec` uses `&'static str` and `fn` pointers today. Move to
   owned strings (`Arc<str>`) and `Arc<dyn Fn>` runs; `Session::registry` becomes extendable
   at runtime; ids are namespaced, never overwrite a built-in; undo labels become owned.
2. **An event bus** in the engine (post-command notifications, already implicit in
   `files_version`).
3. **Render hooks** in `crates/render` (runs contributed after parsing, cache keys extended
   with the contributing extensions' versions).
4. **A widget-tree renderer** in `crates/ui` (and a JSON form for agents).
5. **Settings storage** per extension (`data.json`) through `io`.

## Part 2: the Obsidian plugin bridge

### What an Obsidian plugin is

A `main.js` (CommonJS bundle), a `manifest.json` (`id`, `minAppVersion`, `isDesktopOnly`…),
an optional `styles.css`. It runs in the reference application's Electron renderer and may
use four things:

1. **The public `obsidian` API**: `Plugin`, `App`, `Vault`, `MetadataCache`, `Workspace`,
   `Modal`, `Setting`, `PluginSettingTab`, `Notice`, `ItemView`, `MarkdownRenderer`,
   `requestUrl`… Its TypeScript declarations are published under the MIT licence; the
   bridge reimplements that surface from them (**owner**: confirm this fits the clean-room
   rules, see below).
2. **A browser DOM and CSS**: `createEl`, `containerEl`, often Svelte or React.
3. **CodeMirror 6** editor extensions (`registerEditorExtension`).
4. **Node.js and private internals** (`fs`, `child_process`, `app.internalPlugins`,
   monkey-patching).

### Compatibility levels

| Level | The plugin uses | Bridge |
|---|---|---|
| **1** | the `obsidian` API only (commands, vault, metadata, settings, notices, simple modals) | supported |
| **2** | a "reasonable" DOM: lists, buttons, inputs, settings tabs, rendered-Markdown post-processing, code-block processors | supported through the mini-DOM |
| **3** | heavy Svelte/React views, canvas, rich SVG | only with the optional web-engine host (below) |
| **4** | CodeMirror 6 extensions, Node.js, private internals | not supported |

Heuristic for the first target: plugins whose manifest says `"isDesktopOnly": false` run on
the reference application's mobile apps, so they don't use Node.js; most of them are level 1
or 2 candidates. The level of each plugin is computed by a static scan of its bundle
(imports, `require`, globals used) and confirmed by a smoke test (load, enable, run its
commands on a sample vault, unload).

### Architecture

The bridge is a Pyrite extension (`obsidian-bridge`, name **owner**) that bundles:

- **A JavaScript engine compiled to WASM** (QuickJS, as in the Javy project): `main.js`
  runs inside the bridge's sandbox; no JS engine in the core.
- **The `obsidian` module**: JS shims over the host API. Each call maps to Pyrite
  commands, for example:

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

- **A mini-DOM** (a small DOM implementation in JS; reuse a permissively licensed one, for
  example linkedom, ISC) whose tree is translated into Pyrite's widget tree, and events back;
  the plugin's `styles.css` becomes a CSS snippet (selectors targeting the reference
  application's own DOM won't match: expected, documented).
- **A catalog UI**: the community plugin list, each plugin's level, install (download from
  its repository's release, an explicit user action), enable, disable, update, remove.
  Installed plugins live in `<vault>/.pyrite/extensions/obsidian-bridge/plugins/<id>/`.

Optional, later, **owner**: a *web-engine host* capability in the core for level 3 — a
webview panel on desktop (system webview, not pure Rust) or a real `iframe` in the web build
— exposing the same `obsidian` shims through a message channel. Off by default.

### Open decisions (owner)

1. **JavaScript in the bridge.** AGENTS.md says "Rust only (no handwritten JS/TS)". The shims
   and the mini-DOM are far simpler in JS. Proposal: an exception scoped to the bridge's own
   repository; the core stays 100 % Rust.
2. **Clean room.** The bridge is written from the published MIT type declarations and the
   documentation, and tested against open-source plugins; never from the reference
   application's code. Plugins relying on private internals stay out of reach by design.
3. **Network.** Fetching the plugin list and plugins is network access: only on an explicit
   user action, never in the background, no telemetry (validated policy).
4. **Name.** Using the trademark in the extension's id or title (e.g. "pyrite-obsidian")
   versus a descriptive name with the README's non-affiliation notice ("Obsidian plugin
   bridge" as a description only).
5. **Web-engine host** for level 3: whether to offer it at all.
6. **Plugin licences.** Pyrite never redistributes plugins; the user installs them from their
   authors' repositories under their licences. The catalog shows each licence.

### Risks

- **Speed**: QuickJS interpreted inside a WASM interpreter (`wasmi`) is two interpreters
  deep; heavy plugins (big Dataview queries) may be slow. The prototype measures it;
  `wasmtime` on desktop is the fallback.
- **API drift**: the reference API evolves; the bridge pins a target version (1.8.10) and
  tracks `minAppVersion`.
- **Expectations**: users will try their favourite plugin first; the catalog must show the
  level before installing, and a plugin that fails is disabled with a clear message.

## Milestones (estimates, not measurements)

| # | Milestone | Estimate |
|---|---|---|
| X0 | Prototype (throwaway): QuickJS-in-WASM under `wasmi` loads a tiny real plugin (one command, one vault read); measure load time and call cost | ~15 h |
| X1 | Core: dynamic commands, event bus, extension manifest, install/enable, capabilities, `wasmi` host, `call` and `register-command` | ~60 h |
| X2 | Core: render hooks, widget-tree UI (panels, modals, settings tabs), per-extension settings, CSS snippets from extensions | ~60 h |
| X3 | Bridge level 1: `obsidian` shims for commands, vault, metadata, workspace events, notices, data | ~80 h |
| X4 | Bridge level 2: mini-DOM to widgets, Markdown and code-block processors, modals and settings tabs, catalog UI and level scan | ~150 h |
| X5 | Compatibility campaign: the 100 most used community plugins scanned and smoke-tested, results published | ~100 h, ongoing |

Value at each step: X1–X2 already give Pyrite its own ecosystem (and agents can drive
extension commands through MCP); the bridge adds to it, it is not a prerequisite.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-20 | major | First version: WASM extension system, Obsidian plugin bridge, compatibility levels, open decisions |
