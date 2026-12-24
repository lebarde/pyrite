<p align="center">
  <img src="assets/pyrite.svg" width="128" height="128" alt="Pyrite's icon: a crystal of pyrite whose corners are linked like notes">
</p>

<h1 align="center">Pyrite</h1>

<p align="center">
  <b>Your second brain, at native speed.</b><br>
  A note-taking app written from scratch in pure Rust: your Markdown files in a folder, with Bases, Canvas, maths, diagrams and an AI assistant that reads your notes.<br>
  Every action is a command, for you, your keyboard and your agents. Free software, local first.
</p>

<p align="center">
  <img alt="100% Rust" src="https://img.shields.io/badge/100%25-Rust-b7410e?style=flat-square&logo=rust">
  <img alt="Linux · Android · Web" src="https://img.shields.io/badge/runs%20on-Linux%20%C2%B7%20Android%20%C2%B7%20Web-9c5a0c?style=flat-square">
  <img alt="Windows and macOS: preview builds" src="https://img.shields.io/badge/Windows%20%C2%B7%20macOS-preview%20builds-6b7280?style=flat-square">
  <img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-3a3a3a?style=flat-square">
  <img alt="Status: beta" src="https://img.shields.io/badge/status-beta-c9a227?style=flat-square">
  <br>
  <img alt="553 commands" src="https://img.shields.io/badge/commands-553-9c5a0c?style=flat-square">
  <img alt="16 kinds of Mermaid diagram" src="https://img.shields.io/badge/Mermaid-16%20kinds%20of%20diagram-9c5a0c?style=flat-square">
  <img alt="52 languages" src="https://img.shields.io/badge/languages-52-9c5a0c?style=flat-square">
  <img alt="No telemetry" src="https://img.shields.io/badge/telemetry-none-9c5a0c?style=flat-square">
</p>

<p align="center">
  <a href="#a-tour">Tour</a> ·
  <a href="#build-your-second-brain-by-writing-or-by-asking">AI and agents</a> ·
  <a href="#fast-and-measured">Speed</a> ·
  <a href="#everything-is-a-command">Commands</a> ·
  <a href="#install">Install</a> ·
  <a href="#under-the-hood">Under the hood</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <img src="docs/images/hero.png" width="100%" alt="Pyrite with a note about a concert in Live Preview, and the chat at the right listing the composers of the vault who died before forty, with links to their notes">
  <br>
  <sub>A demo vault of our own text. At the right, a local model (gemma4:26b, on the same machine) read nine notes to answer; the names are links to them.</sub>
</p>

<table>
<tr>
<td width="25%" valign="top">
<h3>⚡ Native speed</h3>
No browser engine inside. A keystroke in the Quick Switcher of a 20,000-note vault takes 2.9 ms; the whole vault is indexed in half a second; it all fits in a few hundred megabytes. <a href="#fast-and-measured">Measured</a>, not promised.
</td>
<td width="25%" valign="top">
<h3>⌨️ Everything is a command</h3>
553 commands, each with an id and typed parameters. The menus, the shortcuts, the palette, the command line, a JSON channel and an MCP server all run the same commands. The keyboard alone reaches everything.
</td>
<td width="25%" valign="top">
<h3>🤖 Built for AI</h3>
A chat that searches and reads your notes with the model you choose, local or not. An MCP server for Claude Code and other agents, a terminal tab to run them beside your notes, and nothing sent anywhere you did not name.
</td>
<td width="25%" valign="top">
<h3>📂 Your files, for good</h3>
Plain Markdown in a folder, saved byte for byte: Pyrite never rewrites what you did not edit. Atomic saves, a local history of each note, deleted notes in the vault's trash. Vaults made with Obsidian open as they are.
</td>
</tr>
</table>

## A tour

<table>
<tr>
<td width="50%" valign="top">
<img src="docs/images/note.png" width="100%" alt="A note with its properties, a callout and a Gantt chart">
<h3>Live Preview, properties, callouts</h3>
Write Markdown and see it formatted as you type; the marks show again only around the caret. Properties, callouts, tasks, tables that wrap their cells to fit, footnotes, embeds, links that follow renames.
</td>
<td width="50%" valign="top">
<img src="docs/images/bases-gallery.png" width="100%" alt="Twelve composers as cards with their covers">
<h3>Bases: your notes as a database</h3>
A <code>.base</code> file turns notes into rows: filters, formulas, sorting, grouping and summaries. Show them as a table, cards, a list or a board, and edit a cell to edit the note's properties.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="docs/images/bases-board.png" width="100%" alt="Projects on a board, grouped by status">
<h3>Boards and tables</h3>
The same notes, grouped by a property, become a board; a formula such as <code>(progress * 100).round() + " %"</code> becomes a column. Undo and redo, copy and paste cells, export as CSV.
</td>
<td width="50%" valign="top">
<img src="docs/images/canvas.png" width="100%" alt="A canvas with groups, cards, a picture and arrows">
<h3>Canvas</h3>
An infinite board for cards, notes, pictures, web pages and bases, in coloured groups, joined by labelled arrows. JSON Canvas files, exported as a picture in one command.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="docs/images/math.png" width="100%" alt="A note with formulas, fractions, roots and a table of intervals">
<h3>Maths</h3>
<code>$…$</code> and <code>$$…$$</code> drawn by Pyrite itself, in STIX Two Math: fractions, roots, sums, matrices, in the text, in tables, in the PDF export.
</td>
<td width="50%" valign="top">
<img src="docs/images/diagrams.png" width="100%" alt="A Gantt chart, a mind map, a timeline, a flowchart and a line chart">
<h3>Diagrams, without a browser</h3>
Mermaid's flowcharts, sequences, Gantt charts, timelines, mind maps, charts and ten more kinds, sixteen in all, laid out and drawn in Rust: instant, and the same in the PDF.
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img src="docs/images/graph.png" width="100%" alt="The graph of the vault, coloured by folder">
<h3>Graph</h3>
Every note and every link, coloured by groups you define, with forces you can tune and a time-lapse of the vault growing. A 20,000-note graph draws in 15 ms.
</td>
<td width="50%" valign="top">
<img src="docs/images/commands.png" width="100%" alt="The commands panel listing the export commands">
<h3>Commands and chat in one place</h3>
<kbd>Ctrl</kbd>+<kbd>P</kbd> opens the commands beside the note, which stays where it is. What no command matches goes to the assistant; <kbd>Tab</kbd> switches between the two.
</td>
</tr>
</table>

<p align="center">
  <img src="docs/images/multicursor.gif" width="720" alt="Four occurrences of TBD selected with Ctrl+D, then replaced at once by typing">
  <br>
  <sub>Several cursors at once: <kbd>Ctrl</kbd>+<kbd>D</kbd> takes the next occurrence, <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>↑</kbd>/<kbd>↓</kbd> adds a cursor above or below.</sub>
</p>

<p align="center">
  <img src="docs/images/themes.png" width="100%" alt="The same note in four themes: default light and dark, Nocturne, Ember">
  <br>
  <sub>Themes and snippets are CSS, transitions and animations included (<a href="docs/theming.md">theming</a>).</sub>
</p>

### Everything in the box

| Writing | Finding | Seeing |
|---|---|---|
| Live Preview, Source and Reading views · Vim, with its mappings and your `.obsidian.vimrc` · multiple cursors · folding · tables that fit the note · templates · daily and unique notes · spell check · Arabic and Hebrew, right to left | Quick Switcher · search with operators, relevance and accents ignored · Replace in Vault · backlinks and unlinked mentions · outline · tags · bookmarks · random note · local graph | Bases (table, cards, list, board) · Canvas · graph · Slides · PDFs (search, outline, select text) · pictures, sounds and videos · an audio recorder |
| **Organising** | **Sharing** | **Making it yours** |
| Tabs, splits and stacked tabs · windows of their own · saved layouts · a terminal in a tab · Note Composer: merge, extract a heading, Split Note by Headings · links updated on rename · local history of each note | Export to PDF (maths, diagrams, page numbers, landscape) · copy as formatted HTML · a canvas as a picture · the graph as SVG · a base as CSV · `pyrite://` links | Light and dark themes, CSS snippets · fonts and sizes · the ribbon and the toolbars · your own shortcuts · 52 languages · the keyboard alone, everywhere |

## Build your second brain, by writing or by asking

Pyrite is meant to be the one place where your knowledge lives and grows. You can build it the classic way, one note and one link at a time. You can also ask for it.

- **Ask the chat.** Open it in the right panel and ask in plain words: « which projects are late? », « summarise what I read about Lili Boulanger », « draft the newsletter from my notes on the concert ». The assistant searches the vault, reads the notes it needs by numbered lines, follows their links, and answers with links back to them. Every step it took and what it cost are shown, folded, under the answer.
- **Use the model you want.** Any server that speaks OpenAI's chat format: a model on your own machine (Ollama, llama.cpp, LM Studio…) or a hosted one. Connectors, models and keys are in Settings › Assistant; a key is kept in a file only you can read. Without a connector, nothing leaves your machine: Pyrite has no telemetry.
- **Let an agent build.** Pyrite is a harness: its MCP server gives Claude Code or any MCP agent the same commands you have, including `note.read`, `note.links`, `note.edit`, `note.create`, `note.move` and `note.delete`. An edit in an open note is one undo step; elsewhere, Pyrite keeps the previous text in the note's local history first. Open a terminal tab, start your agent there, and watch the notes appear in the explorer.
- **Script it.** `pyrite-cli run` runs commands on a vault without a window; `pyrite-cli serve` and `pyrite --control` take JSON lines from your own programs.

```sh
claude mcp add pyrite -- pyrite-cli mcp --vault ~/Notes
pyrite-cli run --vault ~/Notes --cmd 'bases.query={"path":"Composers.base"}'
```

The assistant also changes notes, each change shown for you to accept and put back from the chat; `/dream` has it look back on the week and propose a few changes to review; and `pyrite-cli acp` puts it in an editor that speaks the Agent Client Protocol, such as Zed ([the harness](docs/harness/README.md)).

## Fast, and measured

Pyrite draws its own window with [egui](https://github.com/emilk/egui) and does the work of a frame only for what is on the screen. Every view has a benchmark on generated data much larger than a real vault: 20,000 notes and 200,000 links, a note of 200,000 lines, a canvas of 10,000 cards ([performance.md](docs/performance.md)).

The same machine and the same vault, with Obsidian 1.15.1 timed beside Pyrite 0.7.2 (both in a virtual screen without a GPU, so read the ratios rather than the digits; [the conditions](docs/obsidian-settings-study.md#measured-beside-pyrite)):

| On 20,000 notes | Obsidian 1.15.1 | Pyrite |
|---|---:|---:|
| Launch until every link is resolved | 3.4 s (12 s the first time) | **0.5 s** |
| A keystroke in the Quick Switcher | 27 ms | **2.9 ms** |
| A search that reads every note | 150–200 ms | **26 ms** |
| Typing in a note of 200,000 lines | 24 ms | **5.6 ms** |
| Memory, with that note open | about 4 GB | **370 MB** |

## Everything is a command

Each thing Pyrite does is a command with an id, a label, typed parameters, an example and tests. The window runs them, and so does everything else:

```console
$ pyrite-cli commands | wc -l
553
$ pyrite-cli commands bases | head -4
bases.new             New Base
bases.open            Open Base
bases.embed           Embed Base
bases.renderBlock     Insert Base Block
```

The same id is behind a menu item, a shortcut you can change, a row of the palette, a `--cmd` of the command line, a request on the control channel and a tool call over MCP. So an agent can do what you do, and a feature that exists exists everywhere at once.

## Install

Each release's page holds the packages; the [packaging guide](docs/packaging.md) says how far each was checked.

| System | Files | State |
|---|---|---|
| Linux (x86_64, ARM 64 and 32-bit, x86 32-bit, RISC-V) | `.deb`, `.rpm`, AppImage, `.tar.gz` | used by hand on real vaults; installed and run on Debian, Ubuntu and Fedora |
| Android | APK (`cargo xtask android`, [android.md](docs/android.md)) | used by hand on a phone |
| iOS and iPadOS (`.ipa` for sideloading; App Store later) | unsigned `.ipa` (`cargo xtask ios --device`, [ios.md](docs/ios.md)): sign it yourself with a free Apple ID | runs in the iPhone and iPad simulators, checked by GitHub's CI; the `.ipa` is downloadable for sideloading; not yet on a device |
| Web | files to host | runs in the browser, the vault kept there |
| Windows (x86_64, ARM, x86 32-bit) | installer, portable `.zip` | tests pass; the window not yet tried by hand |
| macOS (Apple Silicon and Intel) | `.dmg` | built; not supported in this version |
| FreeBSD | `.tar.gz` | tests pass |

### On Android, over USB

The releases don't hold an APK yet: build it on a computer and install it over USB debugging.

1. On the phone, turn the developer options on (Settings › About phone, tap *Build number* seven times), then Settings › System › Developer options › *USB debugging*.
2. Plug the phone in and accept the computer's key when the phone asks. `adb devices` lists it.
3. Build and install: `nix develop path:nix/android --command cargo xtask android --install`. With an APK already built: `adb install -r target/android/pyrite-<version>-arm64-v8a.apk`.

The first start makes a vault in the app's own folder. A vault elsewhere (Documents, a synced folder) needs the access to all files, which Pyrite asks for. Uninstalling the app deletes its own folder, notes included. More in [android.md](docs/android.md).

### From the sources

```sh
cargo run -p pyrite --release -- --vault ~/Notes   # the app on a folder of notes
cargo run -p pyrite --release -- .                  # the vault this folder is in
cargo run -p pyrite --release -- --sample           # a sample note, to look around
cargo run -p pyrite -- --install-desktop            # Linux: a menu entry and the icon
cd apps/pyrite-web && trunk serve                   # the web app
```

On NixOS, `nix develop` gives a shell where cargo finds the windowing libraries, and `nix build` makes a Pyrite that finds them alone. Bash completes both programs: add `source <(pyrite --completions bash)` to `~/.bashrc`, and the same for `pyrite-cli`.

## Under the hood

- **Pure Rust, no browser.** egui for the window, Pyrite's own Markdown, TeX and Mermaid renderers, `hayro` for PDFs. The one exception to pure Rust is TLS for the assistant's connections ([architecture](docs/architecture.md)).
- **Never loses your work.** No panic paths in the code (`unwrap`, indexing and `unsafe` are refused by the linter), atomic saves, a guard that puts the document back if anything escapes, and a note changed by another program is never overwritten.
- **Clean room.** Pyrite follows the workflow of Obsidian 1.15.1, observed from the outside and pinned by tests ([behaviour](docs/behavior-parity.md), [what is still missing](docs/gaps.md)). Not a line, icon or asset comes from it; every asset is listed in [ATTRIBUTION.md](ATTRIBUTION.md).
- **Checked by one command.** `cargo xtask ci` runs formatting, clippy, the tests, the assets' licences, the crates' layers, the docs' links, the 52 catalogs, the parity count and the web build.

New to the code? [Come and visit it](docs/code/Start%20here.md): guided tours, in English and in French, to read here or in Pyrite (`cargo run -p pyrite -- --vault docs/code`). Contributors and coding agents start with [AGENTS.md](AGENTS.md).

## Status

Pyrite is in **beta** since 0.8.0: its author uses it every day on real vaults, on Linux and on Android. Windows and macOS are built and tested by the CI but not yet tried by hand; iOS and iPadOS are a preview, checked in the simulator, with an `.ipa` to install yourself. Where it stands and what comes next: [ROADMAP.md](ROADMAP.md); what landed: [CHANGELOG.md](CHANGELOG.md); where it falls short: [docs/gaps.md](docs/gaps.md).

## Licence

[MIT](LICENSE). Assets keep their own open licences, listed in [ATTRIBUTION.md](ATTRIBUTION.md).

<sub>Obsidian is a trademark of its owner. Pyrite is an independent project, not affiliated with or endorsed by it; the name is used only to describe the workflow Pyrite is compatible with and to compare measurements made in the open.</sub>
