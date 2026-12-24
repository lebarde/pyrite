---
tags: [visit]
français: "[[Un coffre s'ouvre]]"
---
A vault is a folder of text files, nothing more. This one holds two: *Shop* says `Buy bread at [[Baker]].`, and *Baker*, in the folder `People`, says when the shop is open. *Baker* knows nothing of *Shop*. Yet open the vault, look at *Baker*, and Pyrite tells you that *Shop* mentions it. It does so in a vault of twenty thousand notes, a fifth of a second after you opened it. This visit looks for where that knowledge comes from. [En français](../Visites/Un%20coffre%20s'ouvre.md).

```mermaid
flowchart TB
folder["the folder"] --> list["1. list the files"]
list --> names["2. know every name"]
names --> read["3. read the notes, on every core"]
read --> index["4. index them, one by one"]
index --> graph["LinkGraph: who links to whom"]
```

## 1. A command, once more

You ran `pyrite --vault notes`. The program reads its arguments, and what it finds there becomes a command, as a click does ([A click becomes an action](A%20click%20becomes%20an%20action.md)):

```rust apps/pyrite/src/main.rs
if let Err(e) = session.run("vault.open", &json!({"path": dir})) {
```

The vault picker of the window and the command line run the same one.

## 2. The way in

[`vault_open`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/cmd/file.rs) is a long list of small duties: save and close the notes of the vault you leave, load the settings of the new one, put it in the list of recent vaults, bring back the tabs you had left. Two lines interest us:

```rust crates/engine/src/cmd/file.rs
let resolved = s.access.check_read(&path)?;
…
let index = crate::vault::reindex(s);
```

The first is a guard. Each session is given a [`FileAccess`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs) when it is born. Yours may read whatever you may. An agent's may be confined to one folder, and then no path gets out of it, not even through a `..` or a symbolic link. The second line is the rest of this visit.

## 3. The list of files

[`reindex`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/vault.rs) starts by walking through the folders, with [`scan_dir_rec`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs). Names that begin with a dot are skipped: `.git`, `.obsidian`, and Pyrite's own `.pyrite`.

And what if a folder refuses to be read? Real disks have some, another user's or the system's:

```rust crates/engine/src/io.rs
// `lost+found` at a drive's root, another user's folder, one nested too deep.
Err(e) => crate::log::debug(&format!("vault scan: left out: {e}")),
```

It is left out, and the vault opens. One closed door doesn't close the house.

## 4. All the names first

Before reading a single note, Pyrite writes down all their names:

```rust crates/engine/src/vault.rs
let mut graph = LinkGraph::with_notes(notes.iter().copied());
```

It looks like a detail, and it changes everything. Suppose the notes were indexed as they come. *Shop* arrives, with its link to a *Baker* nobody has heard of: put it aside. *Baker* arrives: go back through what was put aside. The first version was clumsier still: at each new note, it worked out every backlink of the vault again. Five thousand notes took nearly six minutes; they take half a second now. When every name is known beforehand, a link finds its note the first time, always.

## 5. Reading, on every core

Now the long part: open each file, find its links, tags, headings and properties.

```rust crates/engine/src/vault.rs
let read = crate::parallel::map(&notes, &|note: &&VaultPath| {
```

[`map`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/parallel.rs) cuts the list into as many parts as the computer has cores, sixteen at most, reads them side by side, and gives the answers back in the order of the list. It is allowed because [`read_note`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/graph.rs) needs only the text it is given: it doesn't look at the index, nor at the other notes ([Sharing the work](../Notions/Sharing%20the%20work.md)). That is why it says that *Shop* names *Baker*, and not which note that is. It can't know.

A file that can't be read is still a note: it has a name, so links to it lead somewhere.

## 6. The index, one note at a time

What was read is then put in the index by one worker only, note after note. [`LinkGraph`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/graph.rs) is a set of directories, each answering one question at once:

| Directory | Its question |
|---|---|
| `by_name` | which notes are called *Baker*? |
| `outgoing` | what does *Shop* link to? |
| `incoming` | who links to *Baker*? |
| `tags` | which notes carry `#shop`? |

[`LinkGraph::resolve_links`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/graph.rs) goes from the second to the third. *Shop* links to *Baker*, *Baker* is the note `People/Baker.md`, so *Shop* is added to those who mention it:

```rust crates/engine/src/graph.rs
for target in &new {
    self.incoming.entry(target.clone()).or_default().insert(source.clone());
}
```

Here is what we came for. A backlink is written nowhere. It is a link, read from the other end.

## 7. Two notes with the same name

And if there is a `People/Baker.md` and a `Jobs/Old/Baker.md`? Obsidian picks the shortest path, and a vault must mean the same thing in both programs. So the notes with one name are kept in that order, and [`LinkGraph::resolve`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/graph.rs) takes the first:

```rust crates/engine/src/graph.rs
self.by_path.get(t).or_else(|| self.by_name.get(t).and_then(|v| v.first()))
```

(A link written with its folder, `[[People/Baker]]`, is found in `by_path`, and there is no doubt.)

## 8. Staying right

The index lives in memory, and nowhere else. No file in your vault holds it, so none can be out of date, or in the way of your synchronisation. The price is to build it again at each start; the fifth of a second is what makes that acceptable.

It must then follow what happens:

- **You save a note.** Only that note is read again, as at the end of [A letter reaches the disk](A%20letter%20reaches%20the%20disk.md).
- **Another program touches the vault.** When you come back to the window, it runs `vault.refresh`. The folders are listed again, and only the files whose date or size changed are read ([`reindex_changed`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/disk.rs)).
- **A note appears.** The links that were waiting for its name find it. A fourth directory, `by_key`, knows who had written it.

## See for yourself

The command line shows the index without any window. Who links to the notion of immediate mode, in this very vault?

```text
cargo run -p pyrite-cli -- --verbose run --vault docs/code --cmd 'link.showBacklinks={"path":"Notions/Immediate mode.md"}'
```

It answers in JSON, as it would to an agent:

```text
[pyrite] vault.open {"path":"docs/code"} 4.32 ms ok
[pyrite] link.showBacklinks {"path":"Notions/Immediate mode.md"} 0.16 ms ok
{
  "backlinks": [
    "Carnet/Le mode immédiat.md",
    "Start here.md",
    …
```

The French page is among them, though its text never mentions this one: the link is in its properties, and a link there is a link.

Then break something. In `add_note` (`crates/engine/src/graph.rs`), take away the line that begins with `list.sort_by(|a, b|` and run `cargo test -p pyrite-engine graph`. One test fails, `incremental_backlinks_match_a_full_rebuild`: it adds a note with a shorter path than its namesake, and expects the links to move to it.

## The tests that hold this together

- [`an_unreadable_folder_leaves_the_vault_readable`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs): step 3
- [`confinement_refuses_paths_outside_the_roots`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/io.rs): the guard of step 2
- [`indexing_thousands_of_notes_is_fast`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/graph.rs): step 4, born from the vault that took minutes
- [`results_keep_the_order_of_the_items`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/parallel.rs): step 5
- [`refresh_follows_outside_changes`](https://github.com/lebarde/pyrite/blob/main/crates/engine/src/disk.rs): step 8
