---
tags: [notion, rust]
français: "[[Octets et caractères]]"
---
How long is `été`? Three characters for you, five bytes for the computer: Rust keeps text in UTF-8, where `é` takes two bytes. A place in a text is therefore a number of **bytes** from its start, because going there is then immediate, where counting characters means reading everything before.

The price: some numbers are not places. Byte 1 of `été` is in the middle of the first letter, and cutting there would crash. So Pyrite never cuts without asking:

```rust
let text = "été";
assert_eq!(text.get(0..2), Some("é"));
assert_eq!(text.get(0..1), None);
```

`get` answers `None` where the direct cut, `&text[0..1]`, would crash. The direct one is refused in all the code Pyrite ships by the lint `indexing_slicing`: a wrong number must give a wrong answer at worst, never a lost note.

In Pyrite, a place in a note is a [`Pos`](https://github.com/lebarde/pyrite/blob/main/crates/model/src/lib.rs): the line, then the byte within that line. `Document::check` says whether one is real. As each line counts from its own start, typing in one never moves a place in another.

Met in [A click becomes an action](../Visits/A%20click%20becomes%20an%20action.md) and [A letter reaches the disk](../Visits/A%20letter%20reaches%20the%20disk.md).
