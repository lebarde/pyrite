---
tags: [notion, egui]
français: "[[Le mode immédiat]]"
---
In most window toolkits you create a button, keep it, and change it later. Two things then have to agree, your data and the widget that shows it, and a good part of the bugs come from them not agreeing.

In egui, the toolkit Pyrite draws with, there is no button to keep. The program runs a function that says, from top to bottom, *here is a label, here is a button*, and does it again at every frame:

```rust
if ui.button("Save").clicked() {
    save();
}
```

That line draws the button **and** tells whether it was just clicked. Nothing links the button of this frame to the one of the frame before, except an identifier that egui works out.

What it changes when you read Pyrite:

- **Nothing refreshes the screen.** Change the session, and the next frame shows it. You will look in vain for the code that updates the title after a renaming.
- **What a view keeps is what the session can't know**: how far it scrolled, the text half typed in a field, layouts saved to go faster.
- **The order of the code is the order on the screen**, and of two things in the same place, the last one drawn gets the click.
- **A frame must be cheap.** It runs at every refresh of the screen while something moves, so a view works only on what is in sight. At rest, no frame is drawn at all.

In Pyrite: [`App::window`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/frame.rs) is that function for the whole window. Met in [A click becomes an action](../Visits/A%20click%20becomes%20an%20action.md) and [A letter reaches the disk](../Visits/A%20letter%20reaches%20the%20disk.md).
