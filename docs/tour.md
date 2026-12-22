# A tour of the code

> **Last reviewed:** 2026-11-06 · **Last updated:** 2026-11-06 · **Change:** major (first version) · **Target:** Obsidian 1.8.10

For whoever opens Pyrite's code for the first time. (The visits now have a vault of their own, [`docs/code`](code/Start%20here.md), begun on 2026-12-22; this one will move there.) [`architecture.md`](architecture.md) says what each part is; this page follows one thing through all of them: a letter typed in a note, from the key to the file on the disk. Read it with the code open. The names are real, and `cargo doc --no-deps --open` gives the same parts as a book, each crate opening on what it is for.

## Before the key: what is on screen

The window redraws everything at each frame from the session as it is (`ui::frame`, a page that lists a frame's steps in order). There is no widget tree to keep in step with the note, so the screen can't disagree with it. The note itself is a list of lines (`model::Document`), each kept as written in the file, Markdown included. Nothing else is stored: not headings, not bold. What each line is gets worked out from its text, which is why there is nothing to keep in sync.

## 1. The key becomes a command

You type `a`. The window's `App::keyboard` (`ui::keys`) receives a text event and calls `typed("text.insert", {"text": "a"})`. A shortcut goes the same way: `Ctrl+B` is looked up by `Session::by_shortcut` and becomes `format.bold`. From here on the window has nothing special: a menu, the palette, `pyrite-cli run --cmd …` and an agent over MCP all reach the same place.

`typed` stops first at the window's own rules: Reading view doesn't take typing, and in a table a `|` is text. Then `App::run` (`ui::lib`) calls the session.

## 2. The session runs it

`Session::run` (`engine::session`) is the one door. It finds `text.insert` in the registry, asks it whether it can run, and parses `{"text": "a"}` into its typed parameters. Since this command changes the document, it keeps a copy of the tab and pushes an undo step. Both are cheap: lines are shared by `Arc`, so a copy of a document is a copy of pointers. Consecutive typing joins one undo step.

The command runs inside `catch_unwind`. If it failed, or even panicked, the copy comes back: a half-done edit in someone's notes is worse than none.

## 3. The command edits the model

`insert` (`engine::cmd::text`) is three lines: delete the selection if there is one, `Document::insert_text` at the caret, move the caret. That primitive (`pyrite_model`) checks the position and copies only the line it changes.

A position is a line and a byte offset *within* that line. Editing one line can't shift a position in another; that small rule is why the model stays simple, and why several cursors could be added without any command knowing about them (`engine::cursors`).

Back in `Session::run`, `Document::reclassify` works out each line's kind again: you may just have typed the space that makes `#` a heading. The tab is marked dirty.

## 4. The window shows it

At the next frame, the editor (`ui::editor`) asks what each visible line looks like. `render` turns a line into styled runs: the element (`h2`), the pieces of text and the style nodes they sit in (`a.wikilink > strong`), what to hide in Live Preview. `style` answers each node with a colour and a font, by real CSS rules on a tree that isn't a DOM. Only the line you changed is laid out again: the layout cache keys on the `Arc`'s address, and an unchanged line still has the same one. That's how a frame stays within 16 ms on a note of 200,000 lines.

## 5. The note reaches the disk

`App::run` noted the time of the edit. Two seconds after the last one, `App::autosave` runs `file.save`. The save (`engine::cmd::file`) first checks the file hasn't changed outside Pyrite (`engine::disk`): if it has, it stops and asks, rather than overwrite someone's work. A snapshot goes to File Recovery, the text is written to a new file beside the note, synced, and renamed over it (`io::atomic_write`): at every instant the old note or the new one is whole on the disk.

Then `LinkGraph` indexes the note again, and the graph, the backlinks and the search see what you typed.

## What to remember

- **One door.** Everything goes through `Session::run`, so every guarantee holds for every caller.
- **The text is the truth.** Whatever can be derived from it is, every time.
- **Input is hostile.** Files, parameters and agents may hold anything: no panic, no unchecked index, no unbounded loop. `hostile_params_never_panic` throws junk at every command.
- **A frame costs what is on screen**, not what is in the vault.

## Where to go next

| To understand | Read |
|---|---|
| Why the code is cut as it is | [`architecture.md`](architecture.md), then each crate's first page |
| The rules for working here | [`AGENTS.md`](../AGENTS.md) |
| Debts paid and left | [`refactoring.md`](refactoring.md) |
| What is measured | [`performance.md`](performance.md) |
| What is missing | [`gaps.md`](gaps.md) |
