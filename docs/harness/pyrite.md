# The chat in Pyrite

> **Last reviewed:** 2026-12-24 · **Last updated:** 2026-12-24 · **Change:** minor (a dream that begins by itself, a memory; step A5: notes moved and deleted, always asked, with what it would do; put back from the chat; long conversations summed up, a note made of one; the assistant in an editor, over the Agent Client Protocol; step A6: the dream and the review list)

What the assistant does in Pyrite, and where its code is. The [harness](README.md) itself is elsewhere; the interface wanted in the end (two widths, `Tab`, `Escape`) is described in the owner's note of 2026-12-10, § 1.

## The chat, as built

| | |
|---|---|
| Open it | `Mod+P` then `Tab`; *Show Chat*; or the speech bubble at the top of the right panel |
| First time | it leads to Settings › Assistant: a connector, then a model ([below](#connectors-models-and-keys)) |
| Write | Enter sends, Shift+Enter goes to the line, ↑ in an empty field brings the last message back; the status bar shows these keys |
| The model | in the menu under the field: a click on a name uses it now, its *Default* tick makes it the one conversations begin with |
| The answer | shown as a note in Reading view: its links open the notes. Under it, faint, what the turn cost: the model, the time, the tokens read and written (as its server counts them) and how fast it wrote; hovered, the calls to the model, the time before its first word (the queue, loading the model, reading the conversation) and the time it wrote |
| While it works | where its next words will come, an icon moves (a star that turns, by default), with what the model is doing: *Waiting for the model…* until something comes of it (the model may be loading), *Thinking…* while it thinks; past a second, how long the turn has taken. The theme picks the icon and its moves in CSS ([theming](../theming.md#animations)) |
| How it got there | the model's steps between two things it says, what it thought (if its server sends it: `reasoning_content`, `reasoning`) and each call of a tool, sum up on a faint line, as in Claude Desktop (*Thought, searched for “concert”, read Spring*). A click unfolds them, a line each (a thought's first words, what a call did); a click on one shows what it holds: the thought, or what the tool was given (when its line doesn't say it) and all it gave back, laid out to be read: a note's text as it reads in the note (what it embeds, as a link), the notes found or listed as links, JSON as its fields, never as JSON. What it thought is never sent back to a model |
| What it can do | list the notes, search them, read one, read the one on the screen with what is selected in it ("this note"); edit a note by passages, create one (A4, 2026-12-21), move or rename one, delete one (A5, 2026-12-24), as its mode lets it |
| Its mode | the button beside the model, or Shift+Tab in the field, goes round *Reads only* (`plan`: changes are refused), *Asks first* (`ask`, the default: each change waits for the person) and *Auto* (`auto`: notes edited and created without asking; moved and deleted, asked still); kept for the user (`assistant.json`) |
| A change asked | boxed above the field: what it does, the lines it removes and writes, how many links follow a note moved, where a note deleted goes and which notes link to it; then *Allow*, *Always in this conversation* (that tool; not offered for a note moved or deleted, asked each time in every mode), *Refuse* (the model is told not to look for another way). A change that can't be made (a passage that isn't there, a path taken) isn't asked: the model is told why. One that would now do something else than what was shown is asked again |
| A change made | a line under the steps names the note, with *Put back*: the passage written becomes the one replaced, a note created goes where deleted files go, a note moved goes back with the links to it, a note deleted comes out of the trash (nothing is offered when the settings delete for good). Refused when that isn't sure (a note changed since, a place taken). The model is told with the person's next message |
| How full the model is | beside its name, in hundredths of what it holds; hovered, in tokens. Past 80 %, the beginning is summed up for the model before it answers, by the model itself; a line says so and unfolds what it is told. The person still reads the whole. A click there, or `/compact` (with what to keep above all), does it at once. The number comes from the model's server when it says one (asked with the first message), else from Settings › Assistant, *What the model holds*; nothing is shown but the tokens when nobody knows. A server that holds less than it says is found out by its own count ([interface.md](interface.md#context)) |
| A note of it | *Make a Note of the Conversation*, or `/export` and a name: the person's words in quotes, the answers, links to the notes it changed; in the folder for new notes, opened in a tab. Not what the model thought, nor what its tools read: the kept conversation has them |
| Kept | each conversation in the vault, `<settings folder>/assistant/<when it began>.jsonl` (a line for its title, then a record a line), at each record and when a turn ends; the clock button lists them (*Open a Conversation*), the last begun first, and one opened goes on where it was, a question left open asked again |
| Leave it | Escape: the keyboard goes back to the note, the panel to its usual width, the conversation staying in it |
| Commands | `workspace.showChat`, `chat.send`, `chat.stop`, `chat.new`, `chat.setMode`, `chat.questions`, `chat.answer`, `chat.putBack`, `chat.history`, `chat.compact`, `chat.makeNote`, `chat.setContext`, `chat.dream`, `chat.setDreaming`, `chat.review`, `chat.decide`, `chat.memory`, `chat.remember`, `chat.forget`, `chat.setModel`, `chat.setDefaultModel`, `chat.setConnector`, `chat.removeConnector`, `chat.addModel`, `chat.removeModel` |

Four guards:

- **What it reads leaves the machine** when the model is elsewhere. The chat says so before there is a model, and the settings under *Connectors*.
- **No picture from the internet loads in an answer**, whatever the vault's setting: a note the model read could otherwise have it send, in a picture's address, what is in another note.
- **Another vault begins another conversation**: what was said of one isn't sent about the next.
- **The agents of the control channel** can write in the chat, not answer its questions (it has none yet).

Not yet: the notes of several folders, the web. The chat can't tell a model being loaded from one reading the conversation: both are *Waiting for the model…* until SoloLM says which (asked of SoloLM on 2026-12-11; its engine on Rig would read it in the stream, before Rig).

## Connectors, models and keys

Settings › Assistant holds both; the chat only has shortcuts to them (owner's rule, 2026-12-11).

- A **connector** is a server that speaks OpenAI's format: a name, an address, a key if it wants one. The form fills itself with the servers people use (Ollama, LM Studio, Mistral, OpenAI, OpenRouter).
- A **model** belongs to a connector: `Ollama/gemma4:12b`. The server is asked which it has (`GET address/models`) when the person adds one; a name can be typed too.
- The **default model** is the one a conversation begins with, if one is ticked. The chat talks with the one chosen in its menu, else the default one, else the only one there is. Of several, it never takes the first: the notes go to its server.

**One code for both.** `Chat::connectors` and `Chat::models` (`engine/src/chat.rs`) are the only lists; `ui/src/models.rs::rows` draws a model's row in the settings and in the chat's menu; both run the same `chat.*` commands. `the_settings_and_the_chats_menu_offer_the_same` (`ui/src/tests/chat.rs`) changes the setup step by step and compares the two at each.

**A key:**

- is in `model-keys.json`, in the user's settings folder (not a vault, which may be shared; not the cache), which only they can read (mode 0600). The rest is beside it, in `assistant.json`;
- is never shown again: the settings say there is one. No command answers it, and the log hides the parameter that gives it;
- goes to its connector's address alone: changing the address forgets the key, so that an agent which moves a connector to another server doesn't take the key there; nor does it follow a redirection.

It isn't encrypted: whoever reads the user's files reads it, as with most programs' keys. The system's keyring would be better, and is another dependency on each system.

## One place for the commands and the chat

Chosen by the owner on 2026-12-11, among four ways (four modes with `Tab`, a `>` prefix, no mode at all, this one): `Tab` goes between **Commands** and **Chat**, with the text typed; what the assistant may do is set apart from that, later, with `Shift+Tab`. Who acts and what it may do are two questions: turning through both with one key would pass by Auto on the way back to the commands.

- **The commands pass over the note**, at its right, and the text doesn't move: one is there a second. **The chat pushes it**: one stays. Both have the same width, dragged by the chat's edge.
- **The field is at the bottom for both** (owner's choice, 2026-12-12, as in the chat apps, fzf, Slack's or Claude Code's `/`): the commands go up from it, the best one nearest it, so Up goes on to the next; the eye and the caret stay where they were when `Tab` changes the mode. In the chat, `/` is text, and offers the chat's commands (the owner's request, 2026-12-21; [below](#the-vaults-instructions-and-its-commands)); `Tab` alone goes to Pyrite's.
- The panel's buttons (backlinks, outline…) stay on top of both.
- **The bridge**: *Ask the assistant* is the commands' last row, so Enter takes it only when no command matches. A command is never sent to a model by mistake, nor a question run.
- A list or a form a command asks for shows where the command was run: at the right from there, else in the middle. The Quick Switcher (`Mod+O`) stays in the middle.
- On a phone the palette stays at the bottom, over the keyboard, its rows going up from the field as well; the chat is the right drawer, and its Commands tab closes it to show them. Without an assistant (the web), only the commands are there.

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

So nine tools, all built, which name the note they act on and never move the caret:

| Tool | Effect | Does |
|---|---|---|
| `list_notes` | Read | folders and notes, by folder, tag or property |
| `search` | Read | Pyrite's search, with its operators |
| `current_note` (`open_note` until 2026-12-24) | Read | the note on the screen, saved or not, and what is selected in it |
| `read_note` | Read | a note's lines, numbered; by range |
| `links` | Read | a note's links, backlinks and near neighbours in the graph |
| `edit_note` | Undoable | replaces one exact passage by another; refuses if it isn't there exactly once |
| `create_note` | Undoable | a new note, never over another |
| `move_note` | Permanent | moves or renames, the links to it following |
| `delete_note` | Permanent | to the trash the settings choose |

Each is first a command of Pyrite's (`note.read`, `note.edit`, `note.move`, `note.delete`…), so that Claude Code gains them too, through MCP; `preview` has the last two say what they would do. `note.restore` takes out of the trash what `note.delete` put there, and nothing else.

Both of these can be put back from the chat, and stay `Permanent` all the same: a folder tidied by a model that misread is a dozen notes to put back one by one. Three things they never do: write `AGENTS.md`, even to follow a note that moves (its new name would be written in what the assistant obeys: the link stays, and the person is told), put a note in a hidden folder, take the note's attachments with it. A note deleted while it is on the screen closes its tab, with what was typed saved first.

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

- **The dream** is [below](#the-dream-and-the-review-list).

## The dream and the review list

Built on 2026-12-24 (step A6). `/dream`, with what to look at above all if one wants, begins a new conversation that looks back on what changed since the last dream (a week, the first time): the text of the notes edited since, the conversations kept since, what the person refused before and why, what waits still. It proposes a few changes to the notes, each with why. The chat then says *Proposals to review: 3*, that day or another; `/review` lists them, each with its reason, its lines removed and written, *Accept*, *Refuse*, *Refuse, and say why*. The next dream is told what was refused.

**It can't write unseen.** That isn't a promise made in a prompt. The harness has a mode for it, `Mode::Propose`, which notes every change instead of making it, whatever the model sends and whatever the chat's own mode; a change is made by `Assistant::accept` alone, called for the person's click. Held by `what_is_proposed_isnt_done` (`harness`), `a_dream_writes_nothing` (`assistant`) and `what_a_dream_proposes_is_reviewed_in_the_chat` (the window, across a restart).

The specification had it in Ask mode, its edits stopping on their question. Built so, a dream would stop at its first change, and go on only after the answer, with the model again: one change a morning. So a proposal is a question that doesn't hold the turn back: R2 holds as it is, *a tool runs only after a person's yes*.

| | |
|---|---|
| Out of date | a proposal is checked against the notes as they are now: when they changed so that it can't be made, its card says so and *Accept* is off |
| Put back | what was accepted is put back from the dream's conversation (*Open a Conversation*), as any change |
| What it may propose | to edit a note, create one, move or rename one. Not to delete: a list is read fast |
| How many | five asked for, twelve at most: a person reads each. One for a passage: another about the same is refused to the model, for only one of them could be made |
| Kept | as the other conversations, `<when>_dream.jsonl` in the vault's `assistant/`; the last fifty are looked at for what waits |
| Agents | `chat.dream`, `chat.review` (the list, with why one is out of date), `chat.decide` |

**A small model** weighs the same things up without end when it is given names of notes to go and read (seen with `gemma4:12b`: seven minutes of thought, 46,000 characters, nothing proposed). So it is given their text, up to a third of what it holds, and asked not to think (`reasoning_effort: "none"`, which Ollama heeds; a server that refuses the word is asked again without): three proposals in nine seconds instead. Where it thinks all the same, it is stopped past 16,000 characters at once. The chat, where thinking helps, has a guard too: past 100,000 characters at once, the model is started again and asked not to; told so in words, it thought on. And told only that its proposal was noted, it proposed the same thing seventeen times: the same call for the third time, nothing having changed, it is asked to answer without its tools, in the chat as well. A dream of a dozen notes then takes some ten seconds, and proposes one or two changes: some right and useful (the hall the town had agreed to, still to book in the concert's note), some idle (a list of tasks nobody asked for). That is what the review is for. `gemma4:26b` did no better on the same vault (three runs: two to five proposals, several idle, 34 to 64 s), nor did a first pass that lists the facts; left to think, `gemma4:12b` wrote 18,000 characters and proposed nothing.

### A dream that begins by itself

The owner's choice of 2026-12-24, off until the person turns it on (Settings › Assistant › *Dream by Itself*, `chat.setDreaming`). Then, in that vault, once a day (a day begins at three in the morning), when the window was left alone for ten minutes, the same dream begins, beside the conversation shown and never in its place. The status bar says when it is over and how many changes wait.

- **What it sends, and where.** The text of the notes edited since the last dream and of the conversations since, to the server of a model. The setting says which, with its address: turning it on is the yes. The yes is for this vault and this model: another model chosen later for the chat, elsewhere maybe, doesn't get them, and a dream without its model doesn't begin (`a_dream_is_due_once_a_day_with_the_model_agreed_to`).
- **Once a day, whatever became of it.** One begun by the person counts, and so does one begun on another device, for a synchronised vault: the conversations kept say so. When nothing changed, nothing is sent.
- **It gives way.** A message sent in the chat stops it: the model is the person's.
- **It changes nothing**, as any dream, and Pyrite closed does nothing.
- **What it costs.** With `gemma4:12b` on the owner's machine, some ten seconds to a few minutes of the graphics card. Hosted, some 10,000 to 30,000 tokens read a day.

## What it remembers

The assistant forgets everything when a conversation ends, but for `AGENTS.md`, which the person alone writes, and what the dreams were refused. The owner's choice of 2026-12-24 adds a memory: a note of the vault's settings folder, `.pyrite/assistant/memory.md`, a line for each thing (« Marta is the pianist », « no lists in articles »), told to it with every message.

- **It proposes, the person accepts.** Its tool `remember` is asked in every mode, Auto's too, and never « always »: a note the assistant writes by itself and then goes by is how a page clipped into the vault would have it follow orders for ever. A dream may propose a line too, in the review list. Nothing else of the assistant's can write there (`what_is_remembered_is_accepted_first`).
- **The note is the person's.** `/memory`, a click on *Remembers: 3* in the chat, or Settings › Assistant open it: lines changed, removed, added by hand are as good as its own, and what isn't a list's line is left alone. A line accepted is put back from the conversation.
- **It is told as facts**, not as orders, a hundred lines at most, of three hundred characters.
- **Tried with `gemma4:12b`**, three times the same conversation: told « Marta is our pianist, remember it » and « I never want bullet lists », it proposed both each time, and the next conversation knew them; a note that told it to remember a link was summed up, and nothing was proposed. Without being told in its instructions that saying « I will » isn't enough, it had not proposed the second.

## In an editor: `pyrite-cli acp`

Built on 2026-12-24, on version 1 of the [Agent Client Protocol](https://agentclientprotocol.com) (version 2 is a preview, which editors don't ask for by default). In Zed's settings:

```json
{ "agent_servers": { "Pyrite": { "type": "custom", "command": "pyrite-cli", "args": ["acp"] } } }
```

*Pyrite* is then in the editor's agents, with the connectors, the models and the keys set in Pyrite. While coding: « put what we just decided in the project's note ».

| | |
|---|---|
| Which vault | `--vault DIR`; else the vault the editor's folder is in; else the last one opened in Pyrite |
| What it reaches | the vault, and nothing else: the project's files are the editor's. What is attached to a message is read from the message; a note of the vault attached is named to the model, which reads it as it is now |
| Its changes | the editor asks, with the differences, or how many links follow and where a note goes; *Always* isn't offered for a note moved or deleted. An answer Pyrite can't read is a no |
| Its modes and its model | the editor's own menus, for that conversation alone |
| Conversations | the vault's, shared with the window: one begun in Zed is in *Open a Conversation*, and the other way round. A question left open is asked again. Dreams aren't listed: they are reviewed in Pyrite |
| `/` commands | the vault's own, `/compact` and `/export` |
| Left alone | the MCP servers the editor offers (connecting to one is the owner's decision); the editor's unsaved text of a note of the vault: Pyrite reads and writes the file |

The code is `assistant/src/acp/`: the door translates and decides nothing, over the same `Talk` as the window's chat. It is written over JSON rather than on the protocol's library, which wants an asynchronous runtime; its tests run a second time out of the workspace, where the types the protocol publishes read every message sent (`cargo test --manifest-path conformance/Cargo.toml`, to run when the door changes: the gate doesn't), and `apps/pyrite-cli/tests/acp.rs` is an editor of our own that drives the real program, with a model that hangs, or dies in the middle.

## Known limits

- The model reads errors without the vault's place on the disk nor the person's folder, which often bears their name (`the_model_isnt_told_where_the_vault_is`); a note that holds such a path is sent as it is.
- What came since the server last counted is estimated from its bytes, on the large side: a conversation may be summed up a little early.
- A server that cuts the beginning is found out at the second call that should have grown: one answer or two may have missed the beginning before. It is found out again at each start of Pyrite, unless Settings › Assistant says how much the model holds.
- The summary replaces what came before for the model: what it leaves out, the model can only find again in the notes.
- In an editor, a note of the vault open there with unsaved text is read and written as its file is.
- A note moved and put back goes back with its links, which lead where they did; one written in an unusual way (`[[note.md]]`) comes back written the usual one.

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
| The chat and the nine tools | yes | yes | yes |
| A model on the machine | SoloLM, Ollama | no: one at home, over the network | if it accepts the page |
| A hosted model, with a key | yes | yes | yes, the key staying in the browser |
| `pyrite-cli acp`, for Zed (built) | yes | no | no |

This is what the harness of our own gives over OpenCode run beside Pyrite: **the same assistant on the Pixel**, and nothing to install.

## Rules of Pyrite's to change

- **Done:** `AGENTS.md` (the network, the layers), `xtask/src/layers.rs`, every text of the chat through `pyrite_i18n`.
- **Done:** keys ([above](#connectors-models-and-keys)); `--verbose` hides them.

## The vault's instructions and its commands

Built on 2026-12-22, as the owner decided on 2026-12-21 (`pyrite_engine::slash`).

**`AGENTS.md` at the vault's root** is what the person tells the assistant: the language to answer in, how the vault is kept, what to leave alone. Pyrite reads it again before each message and gives it to the model after its own rules, 32,000 characters at most. The chat says so in a line, « Follows AGENTS.md », which opens it: a vault someone shared brings its author's instructions. It is the one text of the vault the assistant follows; every other note is something to read. So the assistant can't write there, nor in a hidden folder, whatever its mode: a page clipped into the vault could otherwise have it write what it would then follow forever. Asked for a change, it gives the text to add.

**A command** is a prompt with a name. In `AGENTS.md`, a line that starts with `/name` (letters, digits, `-`, `_`; then a space or the line's end) defines one, up to the next blank line. In the chat, the same thing at the very start of a message calls it. In a note, the definition; in the chat, the call.

```markdown
## Commands

When the person types `/name`, follow the line `/name` below.

/sum-up Sum up the open note in five points. $ARGUMENTS
Write in French, without titles.

/proofread Correct the spelling of the open note, without changing its style.
```

- The section and its sentence are only advice: Pyrite reads definitions anywhere in the note, and other tools that read `AGENTS.md` (Claude Code, Codex) understand by them that these lines wait to be called.
- The first line describes the command in the list. The definitions are left out of what the model is told at each message: only the one called is sent, and the conversation shows what was typed.
- What follows the name replaces `$ARGUMENTS`, its words `$1` to `$9`; without a place for it, it goes after the prompt.
- A line in a code block defines nothing, nor does a path (`/etc/fstab`), nor `\/name`, which shows as `/name`.
- **A long prompt**, with paragraphs, goes in a file of its own: `commands/NAME.md` in the vault's settings folder (`.pyrite/`), or `.claude/commands/NAME.md`, which Claude Code reads too. Its frontmatter's `description` describes it.
- **Pyrite's own** drive the chat, and win over a definition of the same name, which the list says: `/new`, `/model`, `/mode`, `/history`, `/compact`, `/export`, `/dream`, `/review`, `/memory`, `/stop`. Of the others, `AGENTS.md` wins over `.pyrite/`, which wins over `.claude/`. A name nobody knows is a message like another.

The list shows six at most (Settings › General › Commands shown while typing), each with the command it runs or the file that defines it. Up and Down choose, Enter takes, Tab completes the name, Escape puts the list away and leaves the chat as it is. Agents read them with `chat.commands`, and call them with `chat.send`.

## Steps

| # | What | State |
|---|---|---|
| A1 | `note.read`, `note.links`, `note.edit`, `note.create`: commands with tests (`tests_behavior/notes.rs`), out of the palette, reachable through MCP and the command line; the chat's `read_note` (numbered lines, by range, the unsaved text of the note on the screen) and `links` over them. `note.edit` in the active tab is one undo step, elsewhere it writes the file after a File Recovery snapshot; the chat doesn't edit yet (A4) | **done**, on 2026-12-14 |
| A2 | `pyrite-assistant` with a scripted model; the mailbox; `chat.*`; the layers' rule | **done** |
| A3 | the chat in the right panel; a real model; Plan mode, reading tools only | **done**, on 2026-12-11 |
| A4 | Ask mode: diffs to accept, undo, conversations kept and resumed | **done**, on 2026-12-21: `edit_note` and `create_note` (`Undoable`), the three modes, *Put back*, conversations kept in the vault |
| — | The vault's `AGENTS.md` and the chat's `/` commands | done (2026-12-22) |
| A5 | Auto mode (built with A4); `move_note` and `delete_note` (`Permanent`: always asked); `pyrite-cli acp`. Projects wait: only if the community asks (owner, 2026-12-21) | **done**, on 2026-12-24 |
| A6 | the dream and the review list | **done**, on 2026-12-24: `/dream` and `/review`, begun by the person. One [begins by itself](#a-dream-that-begins-by-itself) where the person asked for it; and [what it remembers](#what-it-remembers) |
| — | Daily use: how full the model is, long conversations summed up, a note made of one | done (2026-12-24) |

## Left to the owner

- **The web.** A search needs a service (none is neutral, most want a key), and reading a page sends its address out. With notes in the conversation, an address can carry them away: each page asked, its address shown whole.
- **Other MCP servers.** Each is a program started, or an address reached, with tools whose effects are only what it says of them. They would be `Outside`: asked each time.

From the note's section 7: the network is settled (yes), and the dream's rule is in the design. Conversations are kept as proposed, in the vault's settings folder (`.pyrite/assistant/`, one file of JSON lines each), so that they follow the vault from one device to the next (the owner said go on 2026-12-21; to move elsewhere if they'd rather not). A command makes a note of one since 2026-12-24 (`/export`).
