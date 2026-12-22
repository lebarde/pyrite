---
tags: [pyrite, code]
---
Pyrite's code, to be visited like a building: come in, follow one thing from room to room, leave when you like. This folder is a vault: open it in Pyrite (`cargo run -p pyrite -- --vault docs/code`), and the backlinks and the graph will help you around. It reads on GitHub as well.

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

If you remember one thing, let it be this: **the window decides nothing about your notes**. It turns what you do into a *command*, a name and its parameters, and hands it to the engine's `Session`. The menus, the keys, the mouse, the command line and an AI agent all knock on that same door, [`Session::run`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/session.rs).

The other crates (formulas, diagrams, the terminal, the assistant…) hang from these floors; [architecture.md](https://github.com/lebarde/pyrite/blob/main/docs/architecture.md) lists them all.

## The visits

Each takes about ten minutes, with the code open beside. The names and the excerpts are the real ones.

| Visit | En français | What it shows |
|---|---|---|
| [A click becomes an action](Visits/A%20click%20becomes%20an%20action.md) | [Un clic devient une action](Visites/Un%20clic%20devient%20une%20action.md) | the window, the door, a command |

[tour.md](https://github.com/lebarde/pyrite/blob/main/docs/tour.md) is an older visit, shorter: a letter typed, down to the disk.

## The notions

You know how to program but not Rust, or Rust but not egui? Each visit links to the notions it needs, half a page each:

- [Immediate mode](Notions/Immediate%20mode.md): why there are no widgets to be found
- [Asking, not doing](Notions/Asking,%20not%20doing.md): what the borrow checker did to the shape of the window
- [Bytes and characters](Notions/Bytes%20and%20characters.md): why a place in a note is a number of bytes

## Can I trust these pages?

`cargo xtask docs`, part of the checks before each commit, reads them. A function named here that no longer exists, an excerpt that no longer matches its file, a visit whose two languages cite different code: each fails the check. It can't tell whether the *explanation* is still right; if you find one that isn't, that is a bug.
