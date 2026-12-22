---
tags: [visit]
français: "[[Un clic devient une action]]"
---
A note says *Go to Goal now.* You click on **Goal**, and the note *Goal* opens. Between the two, a few hundredths of a second and eight stops. [En français](../Visites/Un%20clic%20devient%20une%20action.md).

```mermaid
sequenceDiagram
actor You
participant W as Window (ui)
participant S as Session (engine)
You->>W: a click, somewhere on the screen
Note over W: which note, which line, which character?
Note over W: a link: follow it
W->>S: run link.followLink, at line 0, byte 9
S->>S: run file.open, Goal.md
S-->>W: done
Note over W: the next frame draws what the session holds
W-->>You: the note Goal
```

## 1. A frame begins

The mouse button comes up. The system tells egui, egui asks for a frame, and [`App::window`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/frame.rs) runs: the whole window, drawn again from top to bottom. There is no button waiting for its click anywhere, which surprises everyone the first time ([Immediate mode](../Notions/Immediate%20mode.md)).

This function is a good first page to read. It is a frame's list of steps, and hardly anything else.

```rust crates/ui/src/frame.rs
self.ready(&ctx);
self.input(&ctx);
self.keyboard_owner(&ctx);
let asks = self.places(ui, &ctx);
```

[`App::places`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/frame.rs) puts each thing where it goes: bars, side panels, then the note in the room that is left.

## 2. The note is laid out, then listens

[`Editor::show_note`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/mod.rs) draws the note. It lays out the lines in sight, no others, and only then claims the area they cover:

```rust crates/ui/src/editor/mod.rs
let (lines, rule_rect) = self.place(ui, look, note, at, runs, rule.as_ref());
…
let resp = ui.allocate_rect(content, if finger { Sense::click() } else { Sense::click_and_drag() });
```

`resp` is egui's answer for that area: is the pointer over it, was it clicked, where? Our click is in there. For egui it hit a large rectangle, nothing more. What was *in* the rectangle is for Pyrite to find out, and `lines`, just made, will tell.

## 3. From a point to a place in the text

Here is the heart of the visit. What you see is not what is in the file:

| In the file | On the screen |
|---|---|
| `Go to [[Goal]] now.` | `Go to Goal now.` |

The brackets are hidden, so the characters don't line up. Each line therefore keeps a small map, a list of [`Seg`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/layout.rs): *these characters shown come from those bytes of the source.*

```rust crates/ui/src/editor/layout.rs
pub(super) struct Seg {
    /// Shown characters (galley char indices).
    pub(super) shown: Range<usize>,
    /// Source bytes in the block.
    pub(super) source: Range<usize>,
```

(A *galley* is egui's word for a text laid out and ready to paint.)

You clicked on the `o` of Goal. [`target_at`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/hit.rs) finds the line under the pointer, and [`Line::link_under`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/layout.rs) does the rest: the character shown there is number 7; the map says it is byte 9 of the source ([why bytes?](../Notions/Bytes%20and%20characters.md)); byte 9 is inside a link. The answer is a `Target::Link`.

One rule comes in here, decided by Pyrite's author. While the caret is *inside* a link, you are writing it, so a click places the caret instead of leaving the note. Ctrl+click (`command`) follows it all the same:

```rust crates/ui/src/editor/hit.rs
(command || !line.edits(link)).then(|| Target::Link(Pos::new(line.block, off)))
```

## 4. The editor asks, it doesn't do

[`Editor::mouse`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/editor/pointer.rs) now knows what was clicked. It opens nothing. It answers with a value, `Action::FollowLink`, which goes back up through the functions that called it.

It couldn't do more if it wanted to: it was lent the session to read, not to change. That is a rule of Rust first, and a good habit second ([Asking, not doing](../Notions/Asking,%20not%20doing.md)).

## 5. The action becomes a command

The drawing is over. [`App::act`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/lib.rs) receives the action, and translates it:

```rust crates/ui/src/lib.rs
if let Ok(r) = self.run_with("link.followLink", json!({"at": at, "newTab": new_tab}))
```

From here on there is no mouse any more, only a name, `link.followLink`, and its parameters in JSON. Ctrl+Enter with the caret on the link, the palette, or an agent asking from another program would arrive with the same name. This is the narrow point of the building: everything passes here.

## 6. The house rules

[`App::run_with`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/lib.rs) adds what only makes sense with a person in front of the window: ask before deleting a file, leave the text alone in Reading view, note the time of the last edit for the autosave. None of them concerns our click. Agents and the command line don't come this way, for there is nobody to ask.

## 7. The door

[`Session::run`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/session.rs) looks the name up in the registry, checks that the command may run now, and runs it. It is worth reading slowly, because every promise Pyrite makes about your notes is kept here, once, for the five hundred commands:

```rust crates/engine/src/session.rs
let before = self.before(spec);
let each = self.cursors_for(spec, params);
…
let result = self.call(spec, params, each);
…
    Err(e) => self.failed(e, before),
```

When a command may change the note, `before` keeps the tab as it is, and `failed` puts it back. (Following a link changes no note: nothing is kept for ours.) And if a command *crashes*, `Session::call` catches the crash and turns it into an error like any other, for a bug in one command must not take your work with it.

## 8. The command

And at last, a function that knows what following a link means, [`follow_link`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/cmd/links.rs). It reads the link at line 0, byte 9, finds the note it names, creates it if it doesn't exist yet, and opens it by knocking on the same door again:

```rust crates/engine/src/cmd/links.rs
s.run("file.open", &json!({"path": opened, "newTab": new_tab}))?;
```

A command made of commands. `file.open` takes care of the note being left (saved if it needs to be), and `follow_link` doesn't have to think about it.

A web address stops earlier: the engine never starts a program. It answers with the address, and `App::act` hands it to your browser.

## And the screen?

Nobody tells the window to show the new note. egui draws one more frame after every event, that frame reads the session, and the session holds *Goal*. The visit ends where it began, at step 1.

## See it for yourself

Start Pyrite so that it says what it runs, and click on a link of this page:

```text
PYRITE_VERBOSE=1 cargo run -p pyrite -- --vault docs/code
```

For the click of this visit, the terminal shows:

```text
[pyrite]   file.open {"newTab":false,"path":"Goal.md"} 0.03 ms ok
[pyrite] link.followLink {"at":{"block":0,"off":9},"newTab":false} 6.51 ms ok
```

The indented line is the command run by the other one; it finishes first, so it comes first.

Then break something. In `target_at`, remove `command ||` and run `cargo test -p pyrite-ui links`. One test fails, `mod_click_on_a_link_opens_a_new_tab_everywhere`: that is how a rule of step 3 is kept.

## The tests that hold this up

- [`a_click_follows_a_link_on_the_carets_line`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/tests/links.rs): step 3, to the pixel
- [`every_view_opens_a_note_by_the_same_gestures`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/tests/gestures.rs): the same clicks, in every view that shows a note
- [`a_failed_command_changes_nothing`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/tests.rs) and [`a_panicking_command_is_contained`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/tests.rs): step 7
