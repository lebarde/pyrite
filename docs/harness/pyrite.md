# Longe in Pyrite

> **Last reviewed:** 2026-12-11 · **Last updated:** 2026-12-11 · **Change:** major (first version)

How Pyrite takes in the [harness](README.md). This file stays in Pyrite when the others leave. The interface itself (the chat in the right panel, its two widths, `Tab`, `Escape`) is described in the owner's note, `bugs/2026-12-10_harnais-ia.md` § 1, and isn't repeated here.

## Not a microbe

The owner's condition: the harness must not spread through Pyrite's code. Three rules, the first two checked by `cargo xtask layers`:

1. **One crate knows Longe**: `pyrite-assistant` (L5). No other manifest names a `longe*` crate.
2. **The engine doesn't know there is an assistant.** It holds a mailbox of plain data, as it already does for agents (`engine::agents`).
3. **The window knows `pyrite-assistant`'s types only**: entries to draw, and commands to run.

The test of it: remove the crate, its mailbox and the chat's view, and Pyrite builds. Each is one folder or one file.

```mermaid
flowchart TB
    U["ui (L6): the chat's view"] -->|"runs chat.send, chat.answer…"| E["engine (L4): Session<br/>+ the mailbox"]
    U -->|"reads what to draw"| A["pyrite-assistant (L5)"]
    A -->|"takes the messages,<br/>runs commands"| E
    A --> L["longe, longe-http"]
    L -->|"HTTP"| M["SoloLM, Ollama, Claude…"]
```

## How it runs

Pyrite already does this for the control channel: a request arrives on a thread, waits in a queue, and `App::logic` answers it on the window's thread once per frame. The assistant is a second such queue.

1. A key, the palette or an agent runs `chat.send {"text": …}`. The command puts it in the mailbox, `session.assistant`.
2. At the next frame, `pyrite_assistant::tick(&mut session)` empties the mailbox, then `Assistant::tick` runs what may run.
3. A thread of `longe-http` hears the model; `on_wake` is `ctx.request_repaint()`.

So `chat.send`, `chat.answer`, `chat.stop`, `chat.setMode`, `chat.new` and `chat.resume` are ordinary commands: they have shortcuts, they are in the palette, and they are tested without a window, with Longe's scripted model.

One of them is closed to agents: **`chat.answer` is refused from the control channel and MCP.** An agent that could say yes in the person's place would undo the whole of the permissions.

## Tools, not all the commands

The owner's note proposed that the model call any command through `execute`. Reading the engine shows three reasons not to begin there.

**Commands act on the open tab.** `text.insert`, `find.replace`, `document.setText` change the note the person is looking at, at their caret. The note's best idea is to go on writing while the assistant works: both would be writing in the same place.

**`mutates: false` doesn't mean harmless.** It means "no undo step". Its own documentation says that such a command may change tabs, panes, bookmarks and settings. Plan mode can't be built on it.

**333 commands are too many to choose from**, for a local model above all.

So eight tools, which name the note they act on and never move the caret:

| Tool | Effect | Does |
|---|---|---|
| `list_notes` | Read | folders and notes, by folder, tag or property |
| `search` | Read | Pyrite's search, with its operators |
| `read_note` | Read | a note's lines, numbered; by range |
| `links` | Read | a note's links, backlinks and near neighbours in the graph |
| `edit_note` | Undoable | replaces one exact passage by another; refuses if it isn't there exactly once |
| `create_note` | Undoable | a new note, never over another |
| `move_note` | Permanent | moves or renames, links updated |
| `delete_note` | Permanent | to `.trash/` |

Each is first a command of Pyrite's (`note.read`, `note.edit`…), so that Claude Code gains them too, through MCP.

`edit_note` has a duty: to deserve `Undoable`. If the note is open, in whatever tab, the edit goes through its document as one undo step. If it isn't, the text goes to the local history (`engine::recovery`) before the file is written, and the chat offers *Put back*. **As long as that isn't done and tested, it is `Permanent` and Auto mode asks.**

Later, `CommandSpec` gains an `.effect(…)`, and commands that declare one open to the assistant, family by family. A command that doesn't is closed. A test runs each `Read` command's example and compares the session and the vault, before and after.

## What a vault changes

- **Notes are foreign text.** A vault holds clipped pages and other people's files. Everything `read_note` returns is [`Foreign`](interface.md#text-from-elsewhere), except the `AGENTS.md` at the vault's root, which the person put there for this.
- **Several folders.** A project is a set of folders, as the owner wants. A session has one vault, so one folder is *the* vault, with its links and its index; the others are read by `list_notes`, `search` and `read_note`, and written only if said so. A second vault treated as a vault, links and all, asks for more than one `vault_root` in `Session`: that is another piece of work.
- **A project is a note.** Its properties say what Pyrite needs, and its text is the instructions:

```yaml
---
type: project
folders:
  - ~/Pictures/Choir (read)
  - ~/Scores (read)
mode: ask
---
The spring concert. Write in French. The programme is in [[Programme]].
```

`chat.new` from that note begins a conversation in that project. Nothing new to learn, and it can be linked, searched and put in a base like any note.

- **The dream** is a conversation begun by itself, in Ask mode. Its edits stop on their question; the review list is the list of those conversations. It can't write unseen: that isn't a promise made in a prompt, it is R2 of [the rules](interface.md#rules-the-tests-hold).

## Modes

| In Pyrite (`Tab`) | In Longe |
|---|---|
| Commands | none: the palette as it is |
| Chat · thinking | `Plan` |
| Chat · writing | `Ask` |
| Chat · auto | `Auto` |

One difference with the note: in auto, what isn't permitted was to be refused without asking. Here it is asked, and the question waits. Refusing makes the model look for another way round; asking doesn't.

## Where it runs

| | Computer | Android | Web |
|---|---|---|---|
| The chat and the eight tools | yes | yes | yes |
| A model on the machine | SoloLM, Ollama | no: one at home, over the network | if it accepts the page |
| A hosted model, with a key | yes | yes | yes, the key staying in the browser |
| `pyrite-cli acp`, for Zed | yes | no | no |

This is what the harness of our own gives over OpenCode run beside Pyrite: **the same assistant on the Pixel**, and nothing to install.

## Rules of Pyrite's to change

When the code comes, not before:

- `AGENTS.md`: "Only `engine::dictionaries` goes on the network" becomes "only `engine::dictionaries` and `pyrite-assistant`". The owner agreed to a second door on 2026-12-11. It contacts the addresses the person typed, after a message they sent or a task they scheduled; no telemetry.
- `xtask/src/layers.rs`: `pyrite-assistant` at L5, and the rule on `longe*`.
- **Keys**: `<profile>/model-keys.json`, mode 0600, as the control channel's key. Never in the vault, which may be synchronised.
- **Every text** of the chat through `pyrite_i18n`, from the values Longe gives.

## Steps

| # | What | Longe |
|---|---|---|
| A1 | `note.read`, `note.edit`, `note.create`, and `links`: commands with tests. **Useful at once**, for Claude Code through MCP | — |
| A2 | `pyrite-assistant` with the scripted model; the mailbox; `chat.*`; the layers' rule | L0 |
| A3 | the chat in the right panel; a real model; Plan mode, `Read` tools only | L1 |
| A4 | Ask mode: diffs to accept, undo, conversations kept and resumed | L2 |
| A5 | projects; Auto mode; `pyrite-cli acp` | L4 |
| A6 | the dream and the review list | L6 |

A1 depends on nothing, A3 is safe by construction: it can't change a note.

## Left to the owner

From the note's section 7: the network is settled (yes), and the dream's rule is in the design. Still open here: **where conversations are kept**. Proposed: `.pyrite/assistant/`, hidden, one file of JSON lines each, with a command that makes a note of one.
