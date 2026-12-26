# The map of subjects

> **Last reviewed:** 2026-12-24 · **Last updated:** 2026-12-24 · **Change:** major (a language model may read the notes) · **Target:** none (Pyrite's own)

The graph view draws a vault as a sky: the notes that link to one another make constellations. The map draws it as land: the notes that speak of the same things are neighbours, whatever their links, and each subject is a region with a name, a colour and a coast. The links are still drawn, so that one between two far subjects is a long line across the map.

The owner scheduled it on 2026-12-24, in this order: a map without any model first; then, their choice of the same day, a small language model that reads the notes, run in Pyrite or by a server ([With a model](#with-a-model)). It is an option: without one, everything here works by the notes' words.

## What there is

| For a person | Command |
|---|---|
| The map: the graph view laid out by subject; `M` over the graph goes from links to subjects and back; Settings › Graph › Layout; *By links* / *By subject* in the graph's panel | `graph.openMap`, `graph.toggleLayout`, `graph.setLayout` |
| A question placed on the map, with the notes that answer it: the field *Ask the map…*, or the palette | `map.search` |
| The related notes, in the right panel: those not linked to the open note first, each with the words that bring them together, and *Link* to write a link to it at the caret | `workspace.showRelated`, `link.related` |
| The map drawn again from nothing | `map.redraw` |
| The model that reads the notes: Settings › Embeddings | `embeddings.list`, `embeddings.use`, `embeddings.download`, `embeddings.addFolder`, `embeddings.remove` |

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
| L2 | `crates/embed` | a language model's files in, texts in; vectors out. No file opened, no window, no network; not built for the web |
| L4 | `engine::embeddings` | which model, where it is, the notes it has to read, their vectors kept; the only part that goes on the network |
| L4 | `engine::vault_map` | which notes, read from the vault; the map kept in the user's cache folder; the work as a value that runs on any thread; the commands in `cmd/map.rs` |
| L6 | `ui::map_work`, `ui::lands`, `ui::related`, `ui::embedding_models` | the threads, begun only when something shows the map; the painting; the panel; the settings' page |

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

What it can't do, and [a model can](#with-a-model): know that `oven` and `four` are one thing, or `car` and `vehicle`, when no note of the vault says both. In the mixed vault of ordinary notes, five subjects of fourteen make one region in both languages (Rome, Japan, programming, video games, stoicism), the others two (`bois` and `joinery`, `voyage` and `touring`). A name is a word of the notes, not always the one a person would choose (`nature` for stoicism).

To judge a change: `PYRITE_ATLAS_NOTES=<folder> cargo test --release -p pyrite-atlas judge -- --ignored --nocapture`, on a folder of notes in the form of ours; it prints these marks and draws the maps.

## What it costs

AMD Ryzen 9 9900X, release build, 2026-12-25 (the memory: 2026-12-24; `cargo xtask bench map`); generated notes of 60 to 300 words on forty subjects.

| Notes | From nothing | On one core | Found in the cache | After an edit | Memory at its peak | On disk |
|---|---|---|---|---|---|---|
| 1,000 | 0.28 s | 0.49 s | 6 ms | 4 ms | 35 MB | 3 MB |
| 5,000 | 0.83 s | 3.0 s | 19 ms | 16 ms | 95 MB | 6 MB |
| 20,000 | 3.5 s | 18 s | 53 ms | 39 ms | 258 MB | 12 MB |

None of it is on the window's thread. A frame of the map of 20,000 notes takes 2.6 ms, against some 11 for the same dots laid out by their links, which move; `link.related` 6 ms. Nothing moves on the map once the dots are there, and the window sleeps (`the_graph_goes_on_the_map_and_back`).

**Where it is offered.** The owner wants it only where the machine can bear it. The measures give a simple ground: *is there a thread beside the window's?* With one, the first map of the biggest vault takes under a minute on a single core of this machine, so minutes at worst on a slow one, once, without holding anything up: every device but the web has it, up to 20,000 notes, the most the graph draws. On the web the page would freeze, so the limit is 750 notes. Over the limit, the command, the switch and the panel say why. (A phone was not measured.)

## With a model

A small language model (an *embedding* model) turns a text into some hundreds of numbers, near ones for near meanings: `oven` and `four`, `car` and `vehicle`. When the person chooses one, the map, the related notes and the questions asked of the map go by it, and the search finds notes [by their meaning](#searching-by-meaning) too. The words still name the regions, and stand for a note the model hasn't read yet.

### Which ones

| | Download | Its network | Notes a second | 1,038 notes, all told | Memory at its peak | Licence |
|---|---|---|---|---|---|---|
| None: the notes' words | | | | 0.4 s | 46 MB | |
| **Granite 97M** (`granite-embedding-97m-multilingual-r2`), the one to begin with | 220 MB | 12 layers | 107 | 10 s | 620 MB | Apache-2.0 |
| Bekko 8M (`bekko-embedding-v1-a8m`) | 246 MB | 4 layers | 340 | 3.8 s | 790 MB | MIT |
| Blink 64M (`blink-multilingual-64M`) | 268 MB | none: a table of pieces of words | 64,000 | 0.7 s | 600 MB | MIT |

(AMD Ryzen 9 9900X, release build, 2026-12-24; a note of some 90 words. A second start finds everything kept: 0.03 s. The program grows by 6 MB.) The first finds a note asked for in other words the best, and is the least to download; Bekko, the smallest network that reads words in their sentence, was the first choice for a day. The three files are about as big, since most of each is its table of a hundred languages' pieces of words.

Any other can be used:

- **from Hugging Face**, by its name there (`intfloat/multilingual-e5-small`): Pyrite downloads its files;
- **from a folder** where it was downloaded by other means: `config.json`, `tokenizer.json` and `model.safetensors`, with `modules.json`, `1_Pooling/config.json` and `config_sentence_transformers.json` when it has them (`hf download` brings them all). It stays where it is. A folder put in `embedding-models/`, in the user's cache folder, is found too;
- **from a server** that answers as OpenAI's does (`POST …/embeddings`): Ollama, LM Studio, vLLM. It is one of the assistant's connectors. Tried with Ollama 0.40 and `embeddinggemma`.

The kinds run here are BERT, RoBERTa, XLM-RoBERTa, ModernBERT and Model2Vec. Another is refused by its name, before its weights are downloaded: run as if it were one of these, it would give numbers that look right and mean nothing. A model of the kind Pyrite can't run can still be a server's.

### Is it better?

Yes, and much, on the notes of [the table above](#is-it-good-enough-without-a-model), judged the same way:

| Notes, French and English mixed | | First | Five | Map | Other language | Regions |
|---|---|---|---|---|---|---|
| Ordinary, 705 | words | 0.96 | 0.94 | 0.93 | 0.80 | 0.85 |
| | Bekko 8M | 0.97 | 0.96 | 0.95 | 0.93 | 0.94 |
| | Granite 97M | 0.98 | 0.96 | 0.97 | 0.94 | 0.97 |
| | Blink 64M | 0.95 | 0.92 | 0.93 | 0.90 | 0.91 |
| Hard, 338 | words | 0.81 | 0.66 | 0.59 | 0.51 | 0.61 |
| | Bekko 8M | 0.83 | 0.77 | 0.76 | 0.69 | 0.76 |
| | Granite 97M | 0.88 | 0.80 | 0.79 | 0.73 | 0.81 |
| | Blink 64M | 0.73 | 0.62 | 0.61 | 0.54 | 0.61 |
| Few notes each, 210 | words | 0.73 | 0.60 | 0.57 | 0.53 | 0.60 |
| | Bekko 8M | 0.98 | 0.91 | 0.92 | 0.86 | 0.94 |
| | Granite 97M | 0.94 | 0.91 | 0.88 | 0.86 | 0.90 |
| | Blink 64M | 0.87 | 0.80 | 0.81 | 0.78 | 0.84 |

The mixed vault of ordinary notes has fourteen subjects: the words make 25 regions of them, Granite and Blink 14, Bekko 15. In one language alone, on hard notes, Blink does worse than the words (0.47 against 0.54 for *Five* in French): it is for speed and for several languages. `multilingual-e5-small`, tried too, is no better than Bekko and three times as slow.

The same limits hold: these are made-up notes. In a vault in one language, whose subjects have words of their own (names above all), the map gains little: the search is what gains. To judge a model: the command of the section above with `PYRITE_ATLAS_MODEL=<its folder>`.

### Searching by meaning

The search pane shows, under the notes that hold the words, eight more at most that are near in meaning (*Near in Meaning*): *how to sleep better* finds the note on caffeine, and the one written in French. `search.meaning` gives them to agents and the command line.

- **For words alone, on the whole vault.** A query with an operator, a phrase in quotes or an exclusion says exactly what it wants, and gets that. The pane's map button (*Search by Meaning*) turns it off, for the vault.
- **It needs the notes read, not the map drawn.** The first search has the model read the vault, and says how far it is; then a search takes some hundredths of a second, after half a second to bring back a model that rested.
- **Nothing says that the vault doesn't speak of something**: the first note for a question on nothing it holds is often as near as a good one. So they come after the words' own, few, and none less than half as near as the first.

Twenty-eight questions, two for each subject of the 705 ordinary notes, one in each language, that avoid the subject's usual words (*the thing I ride to work squeaks*):

| | The first note is on the subject | Among the eight shown | Notes of both languages |
|---|---|---|---|
| Words, all of them in the note | 0 | | 0 |
| **Granite 97M** | 22 | 151 of 223 | 20 |
| Bekko 8M | 21 | 140 of 179 | 19 |
| Blink 64M | 19 | 117 of 180 | 16 |

### What it promises

- **Nothing on the network without a yes, each time.** A download says first that Hugging Face sees who asks. Of the models offered, the revision is fixed and the weights are checked against the sum of those tried.
- **A server gets the text of every note**, again when one changes, and what is searched by meaning. So the yes says it, with the address; and it is for the vault open then, no other (`a_server_is_for_one_vault`). The choice is kept in the person's settings, never in a vault: one that comes from elsewhere can't have its notes sent.
- **With a model that runs here, the notes stay here.**
- **The numbers are the right ones**: the same as `sentence-transformers`, Hugging Face's own (a cosine of 0.99999 or more), for a tiny model of each kind in the tests (`the_vectors_are_the_references`) and for the three offered.
- **A spoilt or hostile model is an error at worst** (`a_spoilt_model_never_panics`).

### How it works

`crates/embed` reads the model: `table.rs` for Model2Vec, `encoder.rs` for the others, over `candle` for the matrices and `tokenizers` for the pieces of words (both Hugging Face's, pure Rust with the features taken). A note is told as its title, tags, headings and text, 4,000 characters at most, read in windows of 512 pieces whose vectors are averaged.

In a window the notes are read beside it, only when something shows the map or the related notes, or a search goes by meaning. Until four fifths of the vault have their vectors, the map is the words' one, with how far the reading is at its foot. What was read is written every twenty seconds: closed in the middle, it goes on from there. The vectors are kept in the user's cache folder, one file for each model; an edit has one note read again. A model that did nothing for two minutes is let go, and comes back in half a second; Settings › Embeddings says after how many, 0 keeping it until Pyrite closes (`embeddings.setRest`). A session that finds every vector kept loads no model.

**The memory goes back to the system** on Linux with glibc (`crates/embed/src/memory.rs`). With Granite 97M and 700 notes, in the window (2026-12-26): 47 MB of its own at the start, 400 once the notes are read, 103 once the model rests; it was 1,660 and 1,220. Freed memory stays with the C library otherwise, in a pool for each thread that did sums: `malloc_trim` empties them, one of Pyrite's few `unsafe`. Fewer pools for the whole program were tried and refused: a search of 20,000 notes took eight times as long.

A question asked of the map is placed by its words at once, then by the model a moment later.

A map drawn from a model isn't promised to be the same to the last bit from one machine to another, as the words' is: the matrices' library sums in the order each processor likes best.

## The owner's choices

On 2026-12-24, after a first version by words alone, which advised to stay there: a model run in Pyrite, two or three to choose from, the smallest by default, any other made easy, and a server such as Ollama as another way. On 2026-12-25: Granite 97M by default, and the search by meaning.

**Whether the map becomes the graph's default** is still open. It isn't: the graph opens by links until told otherwise, and the vault remembers. The recommendation is to keep it so until the owner has lived with the map on a real vault. One line changes it (`GraphLayout`'s default).

## Not done

- What the assistant looks for still goes by words. A search by meaning finds a note, not the passage in it.
- The memory a model leaves on macOS and Windows was not measured; there, the system's own library decides. `pyrite-cli`, when it stays open, keeps its model until it ends.
- Models in GGUF files, or with a last step of their own (`Dense`: LaBSE, EmbeddingGemma), aren't run here: a server can.
- A model on a phone was not tried, and may be too much for its memory. The web has none.
- A person can't rename a region, nor join two.
- The map isn't shared between devices (see [It stays put](#it-stays-put)).
- The map of *Bases* (`bases.viewMap`) is another thing: places in the world.
- A vault of more than 20,000 notes has no map.
- Not tried on a phone, on Windows or on macOS.
