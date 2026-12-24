---
tags: [notion, rust]
français: "[[Les erreurs sont des valeurs]]"
---
In many languages an error is *thrown*: it leaves the function without warning, and somebody, higher up, may catch it. Reading a line of code, you can't tell whether it may go wrong.

In Rust, an error is returned, like any other answer. A function that may fail says so in its type, `Result<Pos, ModelError>`: a position, or the reason why there is none. The compiler warns whoever ignores it. And as passing the error on to one's caller is what one does nine times out of ten, it takes one character, `?`:

```rust
let end = doc.insert_text(caret, "a")?; // failed? return the error, now
```

So when you read Pyrite, the ways out of a function are written in it: a `return`, or a `?`. There are no others.

One case remains: the bug, the thing the author believed impossible. Rust then *panics*, and the program stops. In an editor, that would take away what you were writing. Pyrite has two walls against it:

- **Not writing any.** `unwrap`, `expect` and `panic!`, the usual ways to say *this can't fail*, are refused by the lints `unwrap_used`, `expect_used` and `panic` in all the code Pyrite ships. What can't happen gets an answer anyway, an error or a harmless value.
- **Catching those of others.** [`Session::call`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/session.rs) runs each command inside `catch_unwind`. A panic there becomes a [`CmdError`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/lib.rs), and the note is put back as it was.

Met in [A letter reaches the disk](../Visits/A%20letter%20reaches%20the%20disk.md), and at the door of [A click becomes an action](../Visits/A%20click%20becomes%20an%20action.md).
