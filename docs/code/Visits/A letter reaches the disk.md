---
tags: [visit]
français: "[[Une lettre arrive sur le disque]]"
---
A shopping list says *Buy bred*. You put the caret before the `d` and type an `a`. The word is right at once; two seconds later the file is right too. This visit follows the letter all the way down, and most of it is about one question: how do you change someone's notes without ever losing them? [En français](../Visites/Une%20lettre%20arrive%20sur%20le%20disque.md).

```mermaid
sequenceDiagram
actor You
participant W as Window (ui)
participant S as Session (engine)
participant D as Disk
You->>W: the key a
W->>S: run text.insert
Note over S: a copy kept, one line changed
S-->>W: done
W-->>You: Buy bread
Note over W: two seconds without typing
W->>S: run file.save
S->>D: the whole note, in a new file beside it
S->>D: the new file takes the note's name
```

## 1. The key arrives

A key wakes the window, and a frame begins ([Immediate mode](../Notions/Immediate%20mode.md)). One of its first steps is [`App::keyboard`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/keys.rs), which reads what happened since the last frame. The system says two things: *the key A went down*, which is for the shortcuts, and *here is some text*, which is for typing. The second is right even when the letter took several keys, an `ê` or a Japanese word:

```rust crates/ui/src/keys.rs
self.typed("text.insert", json!({"text": text, "autoPair": true}));
```

Already a command, with its parameters. [`App::typed`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/keys.rs) adds what only the window knows: Reading view takes no typing, and in a table a `|` is text, not a new column. Then it knocks at the door.

## 2. Before touching anything, a copy

The door is `Session::run`, met in [the first visit](A%20click%20becomes%20an%20action.md). This time the command changes the note, so [`Session::before`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/session.rs) keeps the note as it is, first. That copy serves twice: to put everything back if the command fails, and to undo.

A copy of the whole note at each letter sounds mad. It would be, if the note were one long text. It is a list of lines, and a copy of the list *shares* the lines ([Sharing instead of copying](../Notions/Sharing%20instead%20of%20copying.md)).

The undo history doesn't get one step per letter either, or Ctrl+Z would be a punishment. A command may join the typing before it:

```rust crates/engine/src/session.rs
let joins_typing = spec.joins_typing && self.tab.typing_open;
```

Moving the caret closes the typing, and the next letter opens a new step.

## 3. The command

Here is all that typing a letter is, [`insert`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/cmd/text.rs), once the brackets that close themselves are dealt with:

```rust crates/engine/src/cmd/text.rs
delete_selection(s)?;
let end = s.tab.doc.insert_text(s.tab.sel.focus, text)?;
s.tab.sel = Selection::caret(end);
```

Remove what is selected, write, move the caret after. Each `?` means *if this went wrong, stop here and say so* ([Errors are values](../Notions/Errors%20are%20values.md)). There is nothing to clean up on the way out: step 2 has the copy.

## 4. One line changes

[`Document::insert_text`](https://github.com/lebarde/pyrite/blob/main/crates/model/src/lib.rs) is in the `model` crate, which knows neither window nor files. It begins by doubting its caller: is there a line 0, and is byte 7 of it a place between two characters? The position may come from an agent, or from a script written on a bad day. Then it asks for the line, to write in it:

```rust crates/model/src/lib.rs
self.blocks.get_mut(i).map(Arc::make_mut).ok_or(ModelError::NoBlock(i, n))
```

`Arc::make_mut` is where the sharing pays. The copy of step 2 still holds this line, so the line is duplicated now, and only the duplicate changes. One line copied, out of ten or two hundred thousand.

## 5. The kinds follow the text

Back in `Session::run`, one thing is left to do. Had you typed a space after a `#`, the line would have become a heading. Nobody watches for that. After every command that may change the note, [`Document::reclassify_changed`](https://github.com/lebarde/pyrite/blob/main/crates/model/src/lib.rs) looks at the lines that are no longer the same as in the copy, and works out from their text what they are.

It is a rule of the whole building: **the text is the truth**. Headings, tasks, links are never stored beside it, so they can never disagree with it.

The tab is now marked `dirty`: it holds something the disk hasn't got.

## 6. The same frame shows it

All of this took place at the start of the frame. The drawing comes after, reads the session, and finds *Buy bread*. The letter you typed is in the very frame its key asked for.

[`Editor::layout`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/layout.rs) lays out each line in sight, or finds it in its cache. How does it know that a line hasn't changed? It doesn't compare the texts; it looks whether it is the same line, at the same address in memory:

```rust crates/ui/src/editor/layout.rs
let addr = Arc::as_ptr(block) as usize;
if let Some(c) = self.cache.get_mut(&addr)
    && Arc::ptr_eq(&c.block, block)
    && c.key == key
```

The line you typed in was duplicated at step 4: new address, laid out again. The others are where they were. Sharing the lines was meant for undo, and drawing gets the benefit.

## 7. Two seconds of silence

After each edit, `App::run_with` notes the time. At each frame, [`App::autosave`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/lib.rs) looks at how long ago that was:

```rust crates/ui/src/lib.rs
let waited = self.now - t;
if waited >= AUTOSAVE_AFTER {
    self.save_now();
} else {
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(AUTOSAVE_AFTER - waited));
}
```

The `else` matters. At rest no frame is drawn, so nobody would look at the clock: the window asks to be woken when the time comes. Then `save_now` runs `file.save`, a command like any other, through the same door.

## 8. The disk

[`save`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/cmd/file.rs) is a succession of precautions, in the order in which one could lose something.

**Someone else wrote in this file?** Pyrite remembers the date and the size of each file it read. If they changed (a sync tool, another editor), it doesn't write; it keeps both versions within reach, and asks you:

```rust crates/engine/src/cmd/file.rs
crate::disk::check_write(s, &target)?;
```

**The first save over this file?** The version on the disk, from before Pyrite, goes to File recovery.

**A power cut in the middle?** This is the finest trick of the visit, and an old one. The note is never written over. [`atomic_write`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs) writes the text in a new file beside it, waits until the disk has it, then gives it the note's name:

```rust crates/engine/src/io.rs
write(&tmp)?;
fs::keep_permissions(dest, &tmp)?;
fs::rename(&tmp, dest)
```

A renaming is done or not done, never half. Whenever the power goes, the file holds the whole old note or the whole new one.

Last, the vault's index reads the note again ([`saved`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/vault.rs)). The search, the backlinks and the graph now know that you buy bread.

## See for yourself

Run Pyrite so that it tells what it does, and type a letter in a note of a vault you don't mind changing:

```text
PYRITE_VERBOSE=1 cargo run -p pyrite -- --vault a/vault/for/trying
```

For the letter of this visit, the terminal says:

```text
[pyrite] text.insert {"autoPair":true,"text":"<1 chars>"} 0.17 ms ok
[pyrite] file.save {} 18.37 ms ok
```

The letter took less than a millisecond, the save a hundred times more: almost all of it is spent waiting for the disk. Notice `<1 chars>`: the trace says how much you typed, never what.

On Linux, the strace tool shows the trick of step 8 as the system sees it (times left out, paths shortened):

```text
openat(".pyrite-save-114638-4.tmp", O_WRONLY|O_CREAT|O_EXCL) = 20
fsync(20) = 0
rename(".pyrite-save-114638-4.tmp", "Shop.md") = 0
```

Then break something. In `save`, take away the line `crate::disk::check_write(s, &target)?;` and run `cargo test -p pyrite-ui files`. One test fails, `autosave_asks_before_overwriting_an_outside_change`. Without it, a note changed on your phone would vanish the day your computer saves the old one.

## The tests that hold this together

- [`typing_is_one_undo_step_and_caret_moves_split_it`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/tests.rs): step 2
- [`snapshots_share_untouched_blocks`](https://github.com/lebarde/pyrite/blob/main/crates/model/src/lib.rs): step 4
- [`unchanged_lines_come_from_the_layout_cache`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/tests/editor.rs): step 6, which counts the lines laid out after a letter: one
- [`notes_are_saved_after_a_pause_in_typing`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/tests/files.rs): step 7
- [`a_save_never_overwrites_an_outside_change`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/disk.rs) and [`save_then_open_round_trips_and_leaves_no_temporary_file`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs): step 8
