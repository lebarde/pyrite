---
tags: [pyrite, code]
français: "[[Commencez ici]]"
---
Pyrite's code, to be visited like a building: come in, follow one thing from room to room, leave when you like. This folder is a vault: open it in Pyrite (`cargo run -p pyrite -- --vault docs/code`), and the backlinks and the graph will help you around. It reads on GitHub as well. [En français](Commencez%20ici.md).

## The building

Each part may only use the parts under it, and `cargo xtask layers` checks that. So you can stop at any floor and ignore what is above.

```mermaid
flowchart TB
apps["apps: the desktop app, the phones, the web, the command line"] --> ui["ui: the window"]
apps --> agent["agent: the door for programs (MCP, control channel)"]
ui --> engine["engine: the session, its commands, the vault"]
agent --> engine
engine --> render["render: a line of Markdown becomes styled pieces"]
engine --> formats["formats: files read and written"]
engine --> style["style: the CSS of the themes"]
render --> model["model: the note, a list of lines"]
formats --> model
```

The other crates (formulas, diagrams, the terminal, the assistant…) hang from these floors; [architecture.md](https://github.com/lebarde/pyrite/blob/main/docs/architecture.md) lists them all.

## Four things to remember

- **One door.** The window decides nothing about your notes. It turns what you do into a *command*, a name and its parameters, and hands it to the engine. The menus, the keys, the mouse, the command line and an AI agent all knock at [`Session::run`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/session.rs), so every promise made there holds for all of them.
- **The text is the truth.** A heading, a task, a link are worked out from the Markdown each time, never stored beside it.
- **Whatever comes from outside may be wrong.** Files, parameters, agents: no crash, no endless loop. The test `hostile_params_never_panic` throws junk at every command.
- **A frame costs what is on screen**, not what is in the vault.

## The visits

Each takes about ten minutes, with the code open beside. The names and the excerpts are the real ones.

| Visit | What it shows |
|---|---|
| [A click becomes an action](Visits/A%20click%20becomes%20an%20action.md) | the window, the door, a command |
| [A letter reaches the disk](Visits/A%20letter%20reaches%20the%20disk.md) | how a note changes, how it is drawn again, how it is saved without being lost |
| [A vault opens](Visits/A%20vault%20opens.md) | how Pyrite knows who links to whom, without writing it anywhere |
| [A line becomes pixels](Visits/A%20line%20becomes%20pixels.md) | Markdown read, a theme applied, letters placed and painted |
| [An agent asks](Visits/An%20agent%20asks.md) | how a program drives Pyrite, and what keeps it within bounds |

## The notions

You know how to program but not Rust, or Rust but not egui? Each visit links to the notions it needs, half a page each:

- [Immediate mode](Notions/Immediate%20mode.md): why there are no widgets to be found
- [Asking, not doing](Notions/Asking,%20not%20doing.md): what the borrow checker did to the shape of the window
- [Bytes and characters](Notions/Bytes%20and%20characters.md): why a place in a note is a number of bytes
- [Sharing instead of copying](Notions/Sharing%20instead%20of%20copying.md): why keeping the whole note at each letter costs nothing
- [Errors are values](Notions/Errors%20are%20values.md): what the `?` everywhere are, and why Pyrite doesn't stop on a bug
- [Sharing the work](Notions/Sharing%20the%20work.md): how several cores read a vault without treading on each other
- [From characters to glyphs](Notions/From%20characters%20to%20glyphs.md): what laying out a text means, and why it is kept
- [Declared once](Notions/Declared%20once.md): how a command, its form, its help and what agents read never disagree

## Can I trust these pages?

`cargo xtask docs`, part of the checks before each commit, reads them. A function named here that no longer exists, an excerpt that no longer matches its file, a page whose two languages cite different code: each fails the check. It can't tell whether the *explanation* is still right; if you find one that isn't, that is a bug.

## And then?

| To understand | Read |
|---|---|
| Why a file is made as it is | its first lines: its job, its reasons, and the tests that guard what it promises (`cargo xtask docs` checks they exist) |
| Why the code is cut as it is | [architecture.md](https://github.com/lebarde/pyrite/blob/main/docs/architecture.md), then each crate's first page (`cargo doc --no-deps --open`) |
| The rules for working here | [AGENTS.md](https://github.com/lebarde/pyrite/blob/main/AGENTS.md) |
| What is measured | [performance.md](https://github.com/lebarde/pyrite/blob/main/docs/performance.md) |
| What is missing | [gaps.md](https://github.com/lebarde/pyrite/blob/main/docs/gaps.md) |
