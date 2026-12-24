---
tags: [notion, rust]
français: "[[Demander, ne pas faire]]"
---
Rust lets a value have many readers, or one writer, never both at once. The compiler checks it, and that check is called the *borrow checker*. `&Session` is a reader's pass, `&mut Session` the writer's.

Drawing a note means reading it from everywhere: its lines, its options, its theme. So the function that draws holds a reader's pass from beginning to end, and while it does, nobody can write. A click discovered in the middle of the drawing can't open another note there and then: the page would change under the pen.

Hence a shape you will meet in every view of Pyrite: it returns what it was **asked** for, and its caller does it once the drawing is over.

```rust crates/ui/src/panes.rs
if let Some(action) = self.editor.show(ui, &mut self.look, &self.session) {
    self.act(ctx, action);
}
```

The first line reads the session; when the braces open, the reading is finished, and the second may write. The things asked for are plain values, `Action` for the editor, `GraphAsk` for the graph, `CanvasAsk` for a canvas.

It looks like a constraint, and it is one. It also means that a view can be tested by reading what it answers, and that you never wonder who changes the note while it is being drawn: nobody.

Met in [A click becomes an action](../Visits/A%20click%20becomes%20an%20action.md).
