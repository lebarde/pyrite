# The chat in Pyrite

> **Last reviewed:** 2026-12-11 · **Last updated:** 2026-12-11 · **Change:** major (the palette and the chat, one place)

What the assistant does in Pyrite, and where its code is. The [harness](README.md) itself is elsewhere; the interface wanted in the end (two widths, `Tab`, `Escape`) is described in the owner's note, `bugs/2026-12-10_harnais-ia.md` § 1.

## The chat, as built

| | |
|---|---|
| Open it | `Mod+P` then `Tab`; *Show Chat*; or the speech bubble at the top of the right panel |
| First time | it asks for a server (OpenAI's format: Ollama, SoloLM, llama.cpp…) and a model's name, kept in `assistant.json` in the user's cache folder |
| Write | Enter sends, Shift+Enter goes to the line |
| The answer | shown as a note in Reading view: its links open the notes |
| What it can do | list the notes, search them, read one. **It can't change anything** (`Mode::Plan`, and no tool that would) |
| Leave it | Escape: the keyboard goes back to the note, the panel to its usual width, the conversation staying in it |
| Commands | `workspace.showChat`, `chat.send`, `chat.stop`, `chat.new`, `chat.setModel` |

Four guards:

- **What it reads leaves the machine** when the model is elsewhere. The form says so, before the first message.
- **No picture from the internet loads in an answer**, whatever the vault's setting: a note the model read could otherwise have it send, in a picture's address, what is in another note.
- **Another vault begins another conversation**: what was said of one isn't sent about the next.
- **The agents of the control channel** can write in the chat, not answer its questions (it has none yet).

Not yet: a key (so no hosted model), conversations kept after closing, the notes of several folders, the web.

## One place for the commands and the chat

Chosen by the owner on 2026-12-11, among four ways (four modes with `Tab`, a `>` prefix, no mode at all, this one): `Tab` goes between **Commands** and **Chat**, with the text typed; what the assistant may do is set apart from that, later, with `Shift+Tab`. Who acts and what it may do are two questions: turning through both with one key would pass by Auto on the way back to the commands.

- **The commands pass over the note**, at its right, and the text doesn't move: one is there a second. **The chat pushes it**: one stays. Both have the same width, dragged by the chat's edge.
- **The bridge**: *Ask the assistant* is the commands' last row, so Enter takes it only when no command matches. A command is never sent to a model by mistake, nor a question run.
- A list or a form a command asks for shows where the command was run: at the right from there, else in the middle. The Quick Switcher (`Mod+O`) stays in the middle.
- On a phone the palette stays at the bottom, over the keyboard; the chat is the right drawer. Without an assistant (the web), only the commands are there.

The code is `ui/src/dock.rs`, over `palette.rs` and `chat.rs`.

## Not a microbe

The owner's condition: the harness must not spread through Pyrite's code.

1. **The engine doesn't know there is an assistant.** It holds a mailbox of plain data (`engine::chat`), as for the audio recorder: `chat.send` puts a message in it, the window takes it at the next frame.
2. **The window knows `pyrite-assistant` and `pyrite-harness`** in one file, `ui/src/chat.rs`; it never knows Rig. The app hands it a function that reaches a model (`App::connect`).
3. **Without that function, there is no chat**: the web version has none, and its commands are disabled.

The test of it: remove the three crates, the mailbox, `cmd/chat.rs` and `ui/src/chat.rs`, and Pyrite builds but for the lines that name them.

## How it runs

1. A key, the palette or an agent runs `chat.send {"text": …}`.
2. At the next frame, `App::follow_chat` gives it to the assistant, which runs one step: hears what the model said, runs the tools it asked for, on the window's thread.
3. The model is heard on another thread, which asks the window for a frame when something comes.

## Tools, not all the commands

The owner's note proposed that the model call any command through `execute`. Reading the engine shows three reasons not to begin there.

**Commands act on the open tab.** `text.insert`, `find.replace`, `document.setText` change the note the person is looking at, at their caret. The note's best idea is to go on writing while the assistant works: both would be writing in the same place.

**`mutates: false` doesn't mean harmless.** It means "no undo step". Its own documentation says that such a command may change tabs, panes, bookmarks and settings. Plan mode can't be built on it.

**333 commands are too many to choose from**, for a local model above all.

So eight tools in the end (the first three are built), which name the note they act on and never move the caret:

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

| In Pyrite | In the harness |
|---|---|
| Commands | none: the palette as it is |
| Chat · thinking | `Plan`: the one built |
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

- **Done:** `AGENTS.md` (the network, the layers), `xtask/src/layers.rs`, every text of the chat through `pyrite_i18n`.
- **Keys**, when they come: `<profile>/model-keys.json`, mode 0600, as the control channel's key. Never in the vault, which may be synchronised, nor in a command's parameters, which `--verbose` prints.

## Steps

| # | What | State |
|---|---|---|
| A1 | `note.read`, `note.edit`, `note.create`, and `links`: commands with tests; useful to Claude Code too, through MCP | to do |
| A2 | `pyrite-assistant` with a scripted model; the mailbox; `chat.*`; the layers' rule | **done** |
| A3 | the chat in the right panel; a real model; Plan mode, reading tools only | **done**, on 2026-12-11 |
| A4 | Ask mode: diffs to accept, undo, conversations kept and resumed; a key | next |
| A5 | projects; Auto mode; `pyrite-cli acp` | |
| A6 | the dream and the review list | |

## Left to the owner

From the note's section 7: the network is settled (yes), and the dream's rule is in the design. Still open here: **where conversations are kept**. Proposed: `.pyrite/assistant/`, hidden, one file of JSON lines each, with a command that makes a note of one.
