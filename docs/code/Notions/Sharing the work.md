---
tags: [notion, rust]
français: "[[Partager le travail]]"
---
A computer has several cores, and a program uses only one unless it is told otherwise. Telling it is easy; the trouble starts when two *threads*, two workers, touch the same thing at the same moment. Those bugs show up one day out of a hundred, never when you look.

Rust refuses them at compile time, and with a rule you already know: many readers, or one writer ([Asking, not doing](Asking,%20not%20doing.md)). It holds between threads as well. A type that would be unsafe to share lacks a mark (`Send`, `Sync`), and the code that shares it doesn't compile. Hence the calm with which one writes this:

```rust
std::thread::scope(|scope| {
    scope.spawn(|| read(first_half));
    scope.spawn(|| read(second_half));
}); // both have finished here
```

`scope` waits for its threads before going on, so they may read what belongs to the function without taking it away.

Two habits do the rest in Pyrite:

- **Share out what depends on nothing.** Reading a note needs only its text: a thousand notes can be read in any order. Putting them in the index changes the index, so one worker does it, afterwards. Most of the time is in the first part.
- **Give the answers back in order.** [`parallel::map`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/parallel.rs) returns its results in the order of the input, whichever thread finished first. The same vault gives the same index on one core and on sixteen, and a bug seen on one machine is seen on the others.

Below 64 items it doesn't bother: starting a thread costs more than reading a few notes. And in a browser, where Pyrite has no threads, the same function does the work alone.

Met in [A vault opens](../Visits/A%20vault%20opens.md) and [An agent asks](../Visits/An%20agent%20asks.md).
