# Notes for the user guide

> **Last reviewed:** 2026-11-20 · **Last updated:** 2026-12-24 · **Change:** minor (the map of subjects; the assistant's long conversations, dreams and editors; the extensions)

Pyrite has no guide for the public yet. This page gathers what that guide must say when it is written (the owner's requests), section by section. Write it in the users' words, not the code's; then this page can go.

## Coming from Obsidian with plugins

- What `dataview` and `tasks` blocks, Kanban boards and `ad-…` blocks hold shows at once, without installing anything. The other modules are in Settings › Extensions, to turn on one by one. Pyrite runs no plugin and no script: a `dataviewjs` block stays code, a task query's `filter by function` line is named and left out.
- A board (a note with `kanban-plugin` in its properties) is worked on as a board in Live Preview and in Reading view; Source mode shows its text. Every change of a card is one step to undo.
- In a line of a query, `` `= this.rating` `` shows its answer; put the caret on it to change the query.
- Templates written for Templater: dates, titles, questions work; what computes in JavaScript is left as it is, and Pyrite says which lines.

## Home and End

- Home and End go to the ends of the row the caret is on, as it shows on screen, not of the whole paragraph (owner's request, 2026-12-10). On a heading, a list item, a to-do or a quote, Home first goes to where the text starts, past the `#`, the bullet or the box; pressed again, to the very start of the line.

## The assistant: long conversations, dreams, editors

- The number beside the model's name says how full it is of the conversation. Past 80 %, its beginning is summed up for the model; `/compact`, and what to keep, does it now. Everything stays readable in the chat.
- Ollama often runs a model with less room than the model could have, and cuts the beginning of what it is sent without saying so. Pyrite notices, after an answer or two that may have missed the beginning. Better: start Ollama with `OLLAMA_CONTEXT_LENGTH`, and write the same number in Settings › Assistant, *What the model holds*.
- `/dream` proposes changes and makes none: they wait in *Proposals to review*. Refusing with a reason (« no new notes ») is how the next dream learns. What `/dream` reads (the notes edited and the conversations since the last one) goes to the model's server, as anything asked in the chat.
- A dream can begin by itself once a day, when Pyrite is left alone (Settings › Assistant › *Dream by Itself*, for one vault). The day's notes go to the model's server without a question each time: with a model on your own computer, they don't leave it.
- `/memory` opens what the assistant remembers in this vault. It proposes a line when you tell it something lasting; you accept it, or not. Change the note as you like: it is read again before each message.
- `/dream`, `/review`, `/memory`, `/compact` and `/export` are Pyrite's: a vault's own command of one of these names is hidden, and the list says so; rename it.
- In Zed: `{ "agent_servers": { "Pyrite": { "type": "custom", "command": "pyrite-cli", "args": ["acp", "--vault", "/path/to/Notes"] } } }`. The model and its key are those set in Pyrite. The assistant sees the vault, not the project's files, but for what is attached to the message.
- A note deleted by the assistant goes where Settings › Files and links › Deleted files says; when that is « permanently », there is no *Put back*, and its question says so.

## The assistant's instructions and commands

- `AGENTS.md` at the vault's root tells the assistant how to behave in this vault. A line there that starts with `/name` defines a command of the chat, up to the next blank line; suggest a section « Commands » for them (owner's requests, 2026-12-21). The example and the rules: [harness/pyrite.md](harness/pyrite.md#the-vaults-instructions-and-its-commands).

## The map of subjects

- Without a model, the map reads the words of your notes, on your device, and nothing else: it doesn't know what they mean. Notes that say the same things in the same words are near; the same subject in two languages may make two regions, until some notes mix them.
- It needs notes: with a handful for each subject it is a rough sketch, with twenty or more it is reliable. A clear title, headings and tags help it.
- It changes as little as it can: a note you edit moves only if its subject did. *Redraw the Map* starts afresh. Another device draws its own: the same regions, not in the same places.
- A model that knows meanings makes it much better, above all for a vault in several languages: Settings › Embeddings. Begin with Granite 97M. It is downloaded once (220 MB), then works without the network; it takes some 600 MB of memory while it reads, given back two minutes later (*Free the Memory After* sets how long). Bekko 8M is three times as quick, for a slower computer.
- Another model from Hugging Face works by its name, or from a folder: `hf download intfloat/multilingual-e5-small --local-dir ~/models/multilingual-e5-small`, then *From a folder…*. With Ollama: `ollama pull embeddinggemma`, then *From a server…*. A server gets the text of all the vault's notes: fine on your own computer, think twice elsewhere.
- With a model, the search also finds notes that say it in other words, or in another language: ask as you would a person (*what to do about hard water*), without quotes or operators. They are under *Near in Meaning*, after the notes that hold your words.
- Related Notes, in the right panel, is its everyday use: what you already wrote on this, that you haven't linked yet.

## Links

- A click on a link opens it, Mod+click or the middle button in a new tab. To change a link's text, click beside it, then move the caret into it with the arrows: its source shows, and clicks place the caret in it (owner's rule, 2026-12-21). A right click on the link offers to edit it too.

## Multiple cursors

- **A desktop may take Alt+click before Pyrite sees it** (owner's request, 2026-11-20). XFCE's window manager (xfwm4) uses Alt+click and Alt+drag to move windows by default, so Alt+click never adds a cursor there. Say so, and how to free it: Settings › Window Manager Tweaks › Accessibility › "Key used to grab and move windows", or `xfconf-query -c xfwm4 -p /general/easy_click -s none`. Other desktops do the same out of the box or by a setting (KDE Plasma's Alt+drag to move windows with Meta or Alt, some GNOME and Cinnamon setups, Openbox and other window managers): name those found by then. Give the ways that need no Alt+click: Mod+Alt+Up and Mod+Alt+Down (a cursor above or below), Mod+D (the next occurrence).
- A caret key without Shift goes back to one cursor, the last placed; with Shift every selection grows (Pyrite's own rule, where Obsidian moves every cursor). Settings › Editor › Cursor kept chooses the first placed instead, and Caret keys move all cursors (off by default) moves every cursor, as Obsidian does.
