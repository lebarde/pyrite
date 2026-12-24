---
tags: [notion, egui]
français: "[[Des caractères aux glyphes]]"
---
A text is a list of characters. A font holds drawings, called *glyphs*. Between the two there is more to do than one would think:

- **Choose the font.** Bold isn't a thickness added to the letters: it is another file, with other drawings. Pyrite takes it when the style's weight is 600 or more. If the font lacks a character (an emoji, an Arabic letter), others are tried, in order.
- **Choose the glyphs.** One character doesn't always make one drawing. `é` may be written with two; an Arabic letter changes its shape according to its neighbours.
- **Place them.** Each has its own width, and goes to the next row when there is no room, between two words if possible.

egui does this work, and gives the result a printer's name, a *galley*: the metal tray on which the lines of type were set. A [`Layout`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/layout.rs) of Pyrite holds the galley of a line, and what must be drawn over it. A galley answers the questions one asks of a text in place: which character is under this point, where does the caret go before that one, how tall is it all?

The drawings themselves are made once, for each glyph at each size, and kept in one large picture, the *atlas*. To write a letter is to copy a small rectangle of it.

What to remember when you read the editor: making a galley is slow, painting it is fast. So one keeps the galley as long as its text, its width, its theme and its fonts are the same: that list, with a few details more, is `LayoutKey`.

Met in [A line becomes pixels](../Visits/A%20line%20becomes%20pixels.md) and [A click becomes an action](../Visits/A%20click%20becomes%20an%20action.md).
