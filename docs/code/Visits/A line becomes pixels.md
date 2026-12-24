---
tags: [visit]
français: "[[Une ligne devient des pixels]]"
---
In the file, `- Buy **bread** today`. On the screen, a round bullet, three words, one of them bold. No hyphen, no star. This visit follows the line from one to the other. On the way we'll see where the stars went, and why nothing was lost of them. [En français](../Visites/Une%20ligne%20devient%20des%20pixels.md).

```mermaid
flowchart TB
text["the line, as in the file"] --> runs["runs: what shows, what it is (render)"]
runs --> styled["pieces: which colour, which font (style)"]
styled --> galley["a galley: each letter in its place (egui)"]
galley --> pixels["triangles, then pixels"]
```

## 1. Which lines?

A frame has sixteen milliseconds, and the note may have 200,000 lines. So the first question isn't how to draw a line, but which ones to leave alone. [`Editor::runs`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/place.rs) keeps those in view, and a view's height more on each side, since scrolling will show them next:

```rust crates/ui/src/editor/place.rs
let mut runs = vec![around(viewport.min.y - above - over, viewport.max.y - above + over)];
```

A difficulty hides here. To know which lines are in view, one must know how tall all those above them are, and they were never laid out. [`Heights`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/heights.rs) gives each an estimate from its length, and replaces it by the true height once the line has been shown. The scroll bar of a long note is an educated guess that improves as you read.

Among the lines kept, those laid out before come from the cache ([A letter reaches the disk](A%20letter%20reaches%20the%20disk.md), step 6). Ours is new. Let's go on.

## 2. What is in the line?

The `render` crate answers, and it knows nothing about windows. [`render_line_at`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/lib.rs) first looks at how the line begins: `- `, so this is a list item, called `li`. Then [`parse`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/inline.rs) reads the rest from left to right, and pairs the stars. When two pairs match, it notes three things: the opening, the whole, the closing.

```rust crates/render/src/inline.rs
push(out, kind, open_start, close_end);
push(out, Kind::Marker, close_start, close_end);
```

It *notes* them. The text itself isn't touched, not a byte.

## 3. Hidden, not removed

From these notes, the line is cut into *runs*, pieces that each have one look:

| Bytes | Text | It is | It shows as |
|---|---|---|---|
| 0 to 2 | `- ` | a bullet | a round dot instead |
| 2 to 6 | `Buy ` | | itself |
| 6 to 8 | `**` | syntax, in bold text | nothing |
| 8 to 13 | `bread` | bold text | itself |
| 13 to 15 | `**` | syntax, in bold text | nothing |
| 15 to 21 | ` today` | | itself |

Read the first column again: 0 to 2, 2 to 6, 6 to 8… No gap, no overlap. That is the rule on which the whole editor rests: **the runs cover the line**. The stars are still there, in a run marked [`Display::Hidden`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/lib.rs). This is how a click on *bread* finds its way back to byte 8 ([A click becomes an action](A%20click%20becomes%20an%20action.md), step 3).

It is also how Live Preview works. Put the caret in the word, and the same function, told where the caret is, answers `Display::Text` for its stars. They come back; they had never left.

## 4. What does bold look like?

Up to now, *bread* is `strong` and that is all: `render` has no opinion on colours. The theme has. It is a CSS stylesheet, the language of web pages, and it says:

```css crates/style/src/default.css
strong { font-weight: bold; }
```

But CSS was made for pages, trees of elements that stay in place, and here nothing stays ([Immediate mode](../Notions/Immediate%20mode.md)). So Pyrite asks its question with a path, *where are we?*: in `app`, in `editor`, in `li`, in `strong`. The painter adds each element of the run to the path, and asks for a style:

```rust crates/ui/src/editor/pieces.rs
path.extend(run.nodes.iter().zip(&class_lists).map(|(e, c)| Node::with(e.tag, c)));
let style = look.style(&path);
```

## 5. When two rules disagree

The built-in theme, yours, your snippets: several rules may speak of the same element. [`Theme::cascade`](https://github.com/lebarde/pyrite/blob/main/crates/style/src/lib.rs) collects those whose selector matches the path, and one line settles all their quarrels:

```rust crates/style/src/lib.rs
decls.sort_by_key(|(imp, spec, ord, _)| (*imp, *spec, *ord));
```

First what is marked `!important`, then the more precise selector, then the last to speak. The declarations are applied in this order, each over the one before, so the last word wins. What nobody mentions comes from the parent: *bread* has the size and the colour of its line.

That is a lot of work for each word of each frame. Hence [`StyleCache`](https://github.com/lebarde/pyrite/blob/main/crates/style/src/lib.rs): a note has thousands of words, but only a few dozen different paths. Each is worked out once, until the theme changes.

## 6. From letters to places

Each run now has its text and its look. [`Run::add`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/run.rs) puts them one after the other in a single job for egui, and writes down at the same time which characters shown come from which bytes:

```rust crates/ui/src/editor/run.rs
self.job.append(&p.text, lead, format);
self.note_drawn(p);
self.segs.push(Seg {
    shown: self.chars..self.chars.saturating_add(n),
    source: p.source.clone(),
```

There is the map that the click used in the first visit. A hidden run gives it an entry too, with no character shown.

egui then takes the fonts and works out the place of each letter, going to the next row when the width runs out. The result is called a *galley* ([From characters to glyphs](../Notions/From%20characters%20to%20glyphs.md)). It is the expensive step, and the one the cache of step 1 saves.

## 7. Painting

What is left is simple, and the order matters: what is painted last is on top. [`paint_line`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/paint.rs) does the box of the line, then the background of what has one (code, highlights), then the selection, then the letters:

```rust crates/ui/src/editor/paint.rs
painter.galley(line.origin, Arc::clone(line.galley()), color(layout.style.color));
```

The bullet comes after, drawn as a small disc in the room left for it. egui turns all this into triangles, and the graphics card, which knows nothing else, makes pixels of them.

## See for yourself

The first half of this visit has no need of a window. Ask for the runs of a line:

```text
printf -- '- Buy **bread** today\n' > /tmp/Shop.md
cargo run -p pyrite-cli -- run --file /tmp/Shop.md --cmd 'document.render={"block":0,"mode":"reading"}'
```

It is the table of step 3, in JSON. Then ask the theme what it makes of a path:

```text
cargo run -p pyrite-cli -- run --sample --cmd 'appearance.inspect={"path":"editor > li.ul > strong"}'
```

Look at `font_weight`: 700. Now ask for `editor > li.ul > strong > span.marker`, the stars themselves: 400, and a paler colour. When they do show, they aren't bold. The theme says so in a rule of their own.

Then break something. In `crates/style/src/default.css`, write *strng* for `strong` in the rule of step 4, and run `cargo test -p pyrite-style`. One test fails, `the_built_in_theme_only_names_nodes_of_the_tree`, and it names the line. On the web, a selector with a typing mistake is silent forever. Here the list of what can be selected is known ([`NodeDef`](https://github.com/lebarde/pyrite/blob/main/crates/style/src/vocab.rs)), so the author of a theme is told.

## The tests that hold this together

- [`a_long_note_lays_out_only_what_is_in_view`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/tests/editor.rs): step 1
- [`emphasis_follows_commonmark`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/inline.rs): step 2, and all the traps of the star
- [`runs_cover_the_whole_line_in_order`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/lib.rs) and [`live_preview_hides_syntax_except_on_the_caret_line`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/lib.rs): step 3
- [`shown_and_source_offsets_map_both_ways`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/layout.rs): the map of step 6
- [`hostile_lines_never_panic`](https://github.com/lebarde/pyrite/blob/main/crates/render/src/inline.rs) and [`hostile_stylesheets_never_panic`](https://github.com/lebarde/pyrite/blob/main/crates/style/src/lib.rs): whatever the line, whatever the theme
