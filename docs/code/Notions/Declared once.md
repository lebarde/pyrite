---
tags: [notion, rust]
français: "[[Déclarer une seule fois]]"
---
A command takes parameters. They must be read from JSON, checked, described to agents, shown as a form in the palette, summed up in the help. Five places that say the same thing are five places that will end up saying different things.

Rust has *macros* for this: code that writes code, before the compiler starts. You recognise one by its `!`. In Pyrite, `params!` takes a list of fields written once:

```rust crates/engine/src/cmd/text.rs
params! {
    pub struct Text {
        /// What to type (it replaces the selection).
        text: String,
        /// Follow the auto-pairing settings, as typing in the window does (default: no; the
        /// text is written as given).
        auto_pair: Option<bool>,
    }
}
```

and [writes from it](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/params.rs) a type, its reading, and its description, comments included. `Option` means that a field may be left out; a field that isn't in the list is refused.

The function of the command then receives a `Text`, already read, and not a heap of JSON to go through. If it asks for a field that doesn't exist, it doesn't compile. And if somebody adds a field, the form, the help and the agents know it the same day.

The price: a macro is harder to read than what it writes. Hence a habit when visiting Pyrite: read how a macro is *used*, which is always clear, and open its definition only if you must.

You will meet its sister, `choice!`, for a parameter that is one word among a few, and `json!`, everywhere, which lets one write JSON in the middle of Rust.

Met in [An agent asks](../Visits/An%20agent%20asks.md).
