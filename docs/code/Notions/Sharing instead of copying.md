---
tags: [notion, rust]
français: "[[Partager au lieu de copier]]"
---
In Rust each value has one owner, and it is freed when its owner goes. That is how the language does without a garbage collector. But who owns a line of a note that is at once in the note, in ten undo steps and in the drawing's cache?

`Arc` answers: nobody and everybody. It is a counted label. Making another one costs next to nothing, it only adds one to the count; the line itself is freed when the last label goes.

```rust
let mut line = Arc::new(String::from("Buy bred"));
let kept = Arc::clone(&line); // the same line, two labels
```

The price is that what is shared can't be written: the others would see their line change in their hands (the same rule as in [Asking, not doing](Asking,%20not%20doing.md)). So one writes in a copy, and only when there is a need. `Arc::make_mut` does exactly this: if you hold the only label, write; else, here is a copy of your own.

```rust
Arc::make_mut(&mut line).insert(7, 'a');
// line: "Buy bread", kept: "Buy bred"
```

In Pyrite, a [`Document`](https://github.com/lebarde/pyrite/blob/main/crates/model/src/lib.rs) is a list of such lines, `Vec<Arc<Block>>`. Keeping the note before each command copies the list of labels, not the text. It takes about a millisecond on a note of 200,000 lines, and that is why Pyrite can promise that a failed command changes nothing: the old note is always at hand.

It has a second use, less expected. Two labels on the same line are the same address in memory, so *has this line changed?* is answered without reading it. `Arc::ptr_eq` asks that question all over the editor.

Met in [A letter reaches the disk](../Visits/A%20letter%20reaches%20the%20disk.md).
