# The map of subjects

> **Last reviewed:** 2026-12-24 · **Last updated:** 2026-12-24 · **Change:** major (first version) · **Target:** none (Pyrite's own)

The graph view draws a vault as a sky: the notes that link to one another make constellations. The map draws it as land: the notes that speak of the same things are neighbours, whatever their links, and each subject is a region with a name, a colour and a coast. The links are still drawn, so that one between two far subjects is a long line across the map.

The owner scheduled it on 2026-12-24, in this order: a map without any model first; vectors from a model as an option after it, whose source is theirs to choose ([the owner's choices](#the-owners-choices)).

## What there is

| For a person | Command |
|---|---|
| The map: the graph view laid out by subject; `M` over the graph goes from links to subjects and back; Settings › Graph › Layout; *By links* / *By subject* in the graph's panel | `graph.openMap`, `graph.toggleLayout`, `graph.setLayout` |
| A question placed on the map, with the notes that answer it: the field *Ask the map…*, or the palette | `map.search` |
| The related notes, in the right panel: those not linked to the open note first, each with the words that bring them together, and *Link* to write a link to it at the caret | `workspace.showRelated`, `link.related` |
| The map drawn again from nothing | `map.redraw` |

Agents have the same, and `map.regions` (the regions, or one with its notes), `graph.data {"map": true}` (the dots' places and regions) and `graph.exportSvg {"map": true}` (a picture). In a window, a command never waits for a map being drawn: it answers from the last one, or that it is on its way.

The rest of the graph keeps its sense on the map:

- **Filters** hide dots; the lands stay, they are the vault's. *This note* shows the notes linked to the open one where they are on the map. Files left out in the settings (Excluded files) are left out of the map.
- **Colour groups** go first; a note of none has its region's colour, not its folder's.
- **Tags and missing notes** lie amid the notes that name them.
- **Hover, click, menu, zoom, time-lapse** are the same. A click on a region's name shows the region whole.
- **Dragging a dot** moves the view instead: on the map a place says what a note does, it isn't one's to change. For the same reason the forces and *Replay* aren't offered there.
- **The right panel's graph** stays laid out by links: that is what it is for.

## How it is built

| Layer | Where | What |
|---|---|---|
| L2 | `crates/atlas` | texts in; places, regions, names and coasts out. No file, no window, no network, no other crate of ours but `geom` |
| L4 | `engine::vault_map` | which notes, read from the vault; the map kept in the user's cache folder; the work as a value that runs on any thread; the commands in `cmd/map.rs` |
| L6 | `ui::map_work`, `ui::lands`, `ui::related` | the thread, one drawing at a time and only when something shows the map; the painting; the panel |

From the notes to the map, each step in a file of `crates/atlas/src`:

1. **Words** (`words.rs`). Small letters, no plural, no accent for a word of six letters or more (`jeûne` isn't `jeune`), then its first six letters: that finds the kinships of most languages of Europe without a grammar of any, and some between them (`démocratie`, `democracy`). Function words of seven languages are left out by a list, those of the others by being everywhere. Languages written without spaces (Chinese, Japanese, Thai, Korean) are cut in overlapping pairs of characters.
2. **Weights** (`weigh.rs`). A word counts more in a title, a tag or a heading, and the rarer it is in the vault (TF-IDF). Then latent semantic analysis: the vault's words are brought down to 8 to 64 directions, those its notes spread in the most, by a truncated singular value decomposition. Words met in the same notes come to point the same way.
3. **Neighbours and regions** (`near.rs`, `regions.rs`). Each note's fifteen nearest, exactly. The regions are the groups of notes more tied to one another than chance would have it (Louvain's method): their number is found. A region of 24 notes or more is told in parts the same way.
4. **Places** (`place.rs`, `settle.rs`). t-SNE from a fixed start, then the empty water taken out: the whole is drawn in while each note keeps its room.
5. **Names** (`names.rs`). The words a region says and the others don't, as they are the most often written.
6. **Coasts** (`coast.rs`). Each note raises the ground around it; where the ground is over the sea there is land, of the region that raised it the most. A coast is where that height crosses zero.

### It stays put

People learn a map by heart. A note edited is read again and goes elsewhere only if its subject did; no other note moves (`an_edit_moves_no_other_note`). A note renamed keeps its place. Once a fifth of the notes has changed since the map was drawn, it is drawn again from the places it had, the notes that didn't change held near them, and the regions keep their colours. Measured on the vaults below, half the notes then move by less than 5 to 7 % of the map's radius when a quarter was merely saved again, 8 % (705 ordinary notes) to 18 % (338 hard ones) when a quarter had its text replaced by another's.

The same vault gives the same map, to the bit, on one core and on sixteen, on x86-64 and on WebAssembly (`the_same_notes_give_the_same_map_everywhere` holds the number): nothing is drawn at random, sums are made in a fixed order, and logarithms come from `libm`, not from the system. But a map kept up through a year of edits isn't the one a new device would draw from the same notes: the two have much the same regions, not the same places (one text changed, and a map drawn from nothing has half its notes elsewhere by 14 to 21 % of its radius). That is why it is kept up, not drawn each time.

### What is kept

In the user's cache folder, `maps/<vault>/map`: the notes' paths and places, their directions, the vault's words as numbers, the regions' names. 3 MB for 1,000 notes, 12 MB for 20,000. Nothing is written in the vault but the layout chosen (`.pyrite/options.json`). A temporary vault keeps none. A map that can't be read is drawn again.

## Is it good enough without a model?

**Yes, to be shown, with its limits said.** It was judged on made-up vaults whose subjects are known, fourteen of them (cooking, the vegetable garden, ancient Rome, astronomy, programming, savings, the piano, bicycles, stoicism, sleep, Japan, video games, woodworking, law), in French, in English and mixed. The notes were written by a local model (`gemma4:12b`) and aren't in the repository; the 84 notes of `crates/atlas/src/tests`, on six subjects, are our own.

*First*: how often a note's nearest one is of its subject. *Five*: the share of its five nearest. *Map*: the share of its five neighbours on the map. *Other language*: the share of the five nearest in the other language. *Regions*: how far regions and subjects agree (normalised mutual information, 1 when they are the same). Chance would give 0.07.

| Notes | First | Five | Map | Other language | Regions |
|---|---|---|---|---|---|
| Ordinary notes, French, 353 | 0.96 | 0.94 | 0.91 | | 0.91 |
| Ordinary notes, English, 352 | 0.96 | 0.93 | 0.91 | | 0.89 |
| Ordinary notes, mixed, 705 | 0.96 | 0.94 | 0.93 | 0.80 | 0.85 |
| Hard notes (« unusual aspects, not the obvious ones »), French, 169 | 0.71 | 0.54 | 0.50 | | 0.63 |
| Hard notes, English, 169 | 0.82 | 0.63 | 0.62 | | 0.75 |
| Hard notes, mixed, 338 | 0.81 | 0.66 | 0.59 | 0.51 | 0.61 |
| Notes never used to tune it, mixed, 210 (7 for each subject and language) | 0.73 | 0.60 | 0.57 | 0.53 | 0.60 |
| Our own, mixed, 84 | 0.94 | 0.85 | 0.82 | 0.78 | 0.79 |

What these numbers don't say:

- **They flatter it.** A model repeats itself more than a person does, so the ordinary notes share more words than real ones would. The truth for a real vault is likely between the ordinary notes and the hard ones. Nobody has judged it on their own vault yet.
- **It needs notes.** With seven notes for a subject, two in five of a note's five nearest are strangers; with twenty-five, one in seventeen. A vault of thirty notes has a map, not a reliable one.
- **It was tuned on part of them.** On the notes kept apart, the tuning brought *Five* from 0.43 to 0.51 in French, from 0.39 to 0.54 in English and from 0.49 to 0.60 mixed.

What it can't do, and a model could: know that `oven` and `four` are one thing, or `car` and `vehicle`, when no note of the vault says both. In the mixed vault of ordinary notes, five subjects of fourteen make one region in both languages (Rome, Japan, programming, video games, stoicism), the others two (`bois` and `joinery`, `voyage` and `touring`). A name is a word of the notes, not always the one a person would choose (`nature` for stoicism).

To judge a change: `PYRITE_ATLAS_NOTES=<folder> cargo test --release -p pyrite-atlas judge -- --ignored --nocapture`, on a folder of notes in the form of ours; it prints these marks and draws the maps.

## What it costs

AMD Ryzen 9 9900X, release build, other work running on the machine (2026-12-24, `cargo xtask bench map`); generated notes of 60 to 300 words on forty subjects.

| Notes | From nothing | On one core | Found in the cache | After an edit | Memory at its peak | On disk |
|---|---|---|---|---|---|---|
| 1,000 | 0.65 s | 0.74 s | 8 ms | 7 ms | 35 MB | 3 MB |
| 5,000 | 2.3 s | 5.8 s | 25 ms | 22 ms | 95 MB | 6 MB |
| 20,000 | 7.7 s | 37 s | 58 ms | 46 ms | 258 MB | 12 MB |

None of it is on the window's thread. A frame of the map of 20,000 notes takes 3.8 ms, against some 15 for the same dots laid out by their links, which move; `link.related` 6 ms. Nothing moves on the map once the dots are there, and the window sleeps (`the_graph_goes_on_the_map_and_back`).

**Where it is offered.** The owner wants it only where the machine can bear it. The measures give a simple ground: *is there a thread beside the window's?* With one, the first map of the biggest vault takes under a minute on a single core of this machine, so minutes at worst on a slow one, once, without holding anything up: every device but the web has it, up to 20,000 notes, the most the graph draws. On the web the page would freeze, so the limit is 750 notes. Over the limit, the command, the switch and the panel say why. (A phone was not measured.)

## Vectors from elsewhere

A model that knows languages turns a text into some hundreds of numbers, near ones for near meanings. The map can be drawn from such vectors instead of words, and Pyrite asks no model for them. The door is three commands, marked experimental:

1. `map.missingVectors {"model"}`: the notes the model gave no vector for since they changed, each with the text to turn into one.
2. `map.giveVectors {"model", "notes": [{"path", "of", "vector"}]}`: they are kept in the user's cache folder, per note and per model.
3. `map.setSource {"model"}`: the map is drawn from them; `""` goes back to words.

A note without its vector yet stands by its words. `map.search` takes the question's own `vector`; without one the question goes by its words. Names always come from words.

This was tried with a scripted source only, which knows the subjects: six regions for six subjects, in both languages (`vectors_from_elsewhere_draw_the_map`). It shows that the way works, not how good a real model would be. On 2026-12-24 the machine had no embedding model that may be used: the local server (SoloLM) listed chat models only and answered 404 for embeddings.

## The owner's choices

**Where vectors would come from.** Nothing is chosen, and nothing in the code leans to one.

| | What it means |
|---|---|
| None: words only | Nothing to ship, nothing to send, the same everywhere, 7.7 s for 20,000 notes. Two languages, and synonyms never met together, stay apart |
| A small model run inside Pyrite | Nothing leaves the device. Needs a pure-Rust runtime (`candle` and `tract` are the ones to look at; neither was tried, nor their licence or size checked) and a model file to ship or to download: tens to hundreds of megabytes, a licence to accept, and for a download a new door to the network. The time for a big vault and the gain in quality aren't measured |
| The server named for the chat | No new dependency. But the network rule lets the assistant send what a message needs; this would send **the text of every note**, and again each time one changes: another promise, to be asked for apart. A server on the same machine keeps it local. The server must offer embeddings: the owner's didn't |
| A script or an agent, by the door above | Works today. For people who can write one |

The recommendation: stay with words now, and measure one small multilingual model on the owner's own vault before choosing. What a model would bring first is the two languages meeting.

**Whether the map becomes the graph's default.** It isn't: the graph opens by links until told otherwise, and the vault remembers. The recommendation is to keep it so until the owner has lived with the map on a real vault. One line changes it (`GraphLayout`'s default).

## Not done

- A person can't rename a region, nor join two.
- The map isn't shared between devices (see [It stays put](#it-stays-put)).
- The map of *Bases* (`bases.viewMap`) is another thing: places in the world.
- A vault of more than 20,000 notes has no map.
- Not tried on a phone, on Windows or on macOS.
