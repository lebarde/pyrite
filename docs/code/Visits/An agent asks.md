---
tags: [visit]
français: "[[Un agent demande]]"
---
*Add milk to my list.* This time nobody clicks and nobody types: you said it to an AI agent, and the agent talks to Pyrite. It has no eyes, no mouse, and it makes mistakes. This visit follows its request, and looks at two things: how a program finds its way in Pyrite without knowing it, and what stops it from doing harm. [En français](../Visites/Un%20agent%20demande.md).

```mermaid
sequenceDiagram
actor Agent
participant P as Protocol (agent)
participant S as Session (engine)
Agent->>P: text.insert, with txt = milk
P->>S: run text.insert
S-->>P: unknown parameter txt, accepted: text, autoPair
P-->>Agent: an error, in words
Agent->>P: text.insert, with text = milk
P->>S: run text.insert
S-->>Agent: done
```

## 1. Two doors on the street

The `agent` crate has two ways in:

- [`serve_stdio`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/mcp.rs): Pyrite without a window, started by the agent itself. They write to each other on the standard input and output, one line of JSON per message, following MCP, a convention that agents share.
- [`serve`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/control.rs): the *control channel* of a window already open. The agent works in the note under your eyes.

Behind them there is one corridor, [`handle`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/protocol.rs), and at its end a line you know by heart:

```rust crates/agent/src/protocol.rs
s.run(command, &p).map_err(|e| e.to_string())
```

`Session::run`, the door of [the click](A%20click%20becomes%20an%20action.md) and of [the letter](A%20letter%20reaches%20the%20disk.md). An agent can do what you can, no more, and with the same promises.

## 2. What can one ask for?

Pyrite has more than five hundred commands. An agent that discovers it has to be told, but not everything at once: what one tells an agent is read again at each of its turns, and paid for each time.

So MCP shows only seven tools, and two of them are enough for nearly everything: `list_commands`, which describes the commands one is curious about, and `execute`, which runs one.

```rust crates/agent/src/mcp.rs
"execute" => crate::protocol::handle(s, &req("engine.execute", args.clone())),
```

And who keeps the descriptions up to date? Nobody. They come from the very place where the command says what it takes ([Declared once](../Notions/Declared%20once.md)):

```rust crates/engine/src/cmd/text.rs
pub struct Text {
    /// What to type (it replaces the selection).
    text: String,
```

The comment you have just read is what the agent reads.

## 3. The mistake

Our agent didn't ask. It guessed, and wrote `txt` for `text`. Many programs would ignore a word they don't know, insert nothing, and answer *done*. The agent would then tell you that the milk is on the list.

In Pyrite, [`parse`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/params.rs) reads the parameters before the command begins, and refuses what it doesn't expect. The answer is written for someone who can correct themselves:

```text
bad parameters: unknown parameter `txt`; accepted: `text`, `autoPair`
```

One last delicacy: for MCP this isn't a breakdown of the protocol, but the *result* of the tool, marked as an error. An agent's software may keep a breakdown to itself; a result, it shows to the agent.

```rust crates/agent/src/mcp.rs
Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
```

The agent reads, writes `text`, and the milk is on the list.

## 4. The hedge

An agent reads things written by others: a web page, a note received. One of these may tell it to go and look elsewhere on your disk. One can't make an agent immune to that. One can put a hedge around the garden:

```text
pyrite-cli mcp --read-root ~/Notes --write-root ~/Notes
```

Each command that touches a file must show its path to [`FileAccess`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs) first:

```rust crates/engine/src/io.rs
Some(root) if resolved.starts_with(root) => Ok(resolved),
Some(root) => Err(CmdError::Access(format!("outside the {what} root {}: {}", root.display(), p.display()))),
```

The word that matters is `resolved`: the path once its `..` and its symbolic links have been followed. `~/Notes/../.ssh` begins with `~/Notes`, and that is of no use to it.

Without these two options, the agent has your own rights. It is said in [mcp.md](https://github.com/lebarde/pyrite/blob/main/docs/mcp.md), and it is worth knowing.

## 5. The key

The control channel, for its part, listens on a port of your computer. Any program running on it can knock, and even a web page can try. So each window that opens a channel draws a key at random, and writes it in a file that you alone may read. Whoever gives the right key can read your files already, and gains nothing by coming through here.

```rust crates/agent/src/control.rs
if !same_key(k, key) {
```

[`same_key`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/control.rs) compares all the letters, even when the first is wrong. A comparison that stopped at the first difference would answer a little faster to a wholly wrong key than to a nearly right one, and with patience one can guess a key from such small delays.

## 6. In your window

The channel has its own threads, and the session belongs to the window's ([Sharing the work](../Notions/Sharing%20the%20work.md)). Nobody shares it: they leave a message. The channel drops the request in a letter box, wakes the window up, and waits for the answer. At the start of the next frame, [`App::logic`](https://github.com/lebarde/pyrite/blob/main/crates/ui/src/lib.rs) empties the box:

```rust crates/ui/src/lib.rs
let pending: Vec<ControlRequest> = rx.try_iter().collect();
for req in pending {
    let reply = handler(&mut self.session, &req.request);
    let _ = req.reply.send(reply);
}
```

So an agent never changes a note while it is being drawn, nor between two halves of what you are doing. Its command comes before yours or after. And as it went through the door, it left an undo step: if you don't like the milk, Ctrl+Z.

## See for yourself

You can be the agent. In an empty folder, with one line per message:

```text
echo '- bread' > Shop.md
pyrite-cli mcp --read-root . --write-root .
```

(From the sources: `cargo build -p pyrite-cli`, then `target/debug/pyrite-cli`.) Type, or paste:

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"execute","arguments":{"command":"text.insert","params":{"txt":"milk"}}}}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"batch","arguments":{"steps":[{"command":"file.open","params":{"path":"Shop.md"}},{"command":"caret.docEnd"},{"command":"text.insert","params":{"text":"\n- milk"}},{"command":"file.save"}]}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"execute","arguments":{"command":"file.open","params":{"path":"../secret.md"}}}}
```

The first gets the error of step 3, the second writes the milk in the file, the third runs into the hedge.

Then break something. In `serve_connection` (`crates/agent/src/control.rs`), write `false` for `!same_key(k, key)`, so that any key opens, and run `cargo test -p pyrite-agent`. One test fails, `requests_need_the_key`.

## The tests that hold this together

- [`schemas_are_listed_and_wrong_parameters_named`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/mcp.rs): steps 2 and 3
- [`confinement_refuses_paths_outside_the_roots`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs): step 4
- [`a_slow_or_crowding_client_is_turned_away`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/control.rs) and [`the_key_file_is_readable_by_its_user_only`](https://github.com/lebarde/pyrite/blob/main/crates/agent/src/control.rs): step 5
- [`hostile_params_per_schema_never_panic`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/tests.rs): every kind of nonsense, for every parameter of every command
