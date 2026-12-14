# Keymaps: Vim, then Helix and Emacs

> **Last reviewed:** 2026-11-10 · **Last updated:** 2026-12-14 · **Change:** minor (search highlighting; mappings and `.obsidian.vimrc`) · **Target:** Obsidian 1.8.10

Obsidian 1.8.10 has one setting for this, Settings › Editor › Vim key bindings (CodeMirror's Vim mode). The owner asked for Vim first, and for Helix and maybe Emacs after it (2026-11-10): a keymap is a way of typing, chosen in the settings, and the three share most of their parts. Helix and Emacs wait a long while: they come after the rest of the work list (owner's decision, 2026-11-10). This page is the design and what is done of it ([gaps.md](gaps.md) #26).

## The idea

A keymap is a **grammar over keys**, run by the engine, that ends in ordinary edits of the note. It lives in `engine::keymap`, below the window, so that it is tested without one and works from the command line, the control channel and MCP like everything else:

- `editor.setKeymap {"keymap": "vim"}` chooses it (saved with the vault, as Obsidian saves its Vim setting with the vault); `default` is the editor as it is without one.
- `keys.press {"keys": "d2w"}` presses keys, in Vim's notation (`<Esc>`, `<CR>`, `<C-r>`, `<lt>` for `<`). It answers the mode after them and the keys still waiting (`d2` waits for its motion). The window sends every key of the note's editor there while a keymap other than `default` is on and takes them; the rest (`Mod+P`, the panels' keys) goes on to the registry's shortcuts.

One `keys.press` is one step of undo when it changes the note (`dw`, `3dd`, `p`): the grammar opens the step itself (`Session::one_step`), so that `u` and `<C-r>` can be undo and redo, as in Vim, from inside it.

## The parts, shared by the keymaps

| Part | What it is | Vim | Helix | Emacs |
|---|---|---|---|---|
| `keymap::keys` | keys parsed from their notation, and back | yes | yes | yes |
| `keymap::motion` | where a motion goes from a position: by character, line, word (`w` `b` `e`, small and big words), to a line's ends, to a character (`f` `t`), to the matching bracket, by paragraph, to the note's ends | yes | the same, as selections | the same, by chords |
| `keymap::object` | the range of a text object: a word, a quoted string, a bracketed group, a paragraph, inner or around | `iw` `a(` | `mi` `ma` | — |
| `keymap::edit` | what an operator does to a range, by character or by line: delete, change, yank, indent, unindent, case | `d` `c` `y` `>` `g~` | `d` `c` `y` `>` `~` | `C-w` `M-w` |
| `keymap::registers` | where yanked and deleted text goes, whole lines or not: the unnamed register, `a` to `z`, `0`, `+` (the clipboard) | yes | yes | the kill ring |
| `query::regex` | a regular expression compiled within Pyrite's limits (size, memory), shared with the search pane | its patterns, translated (`vim::pattern`) | yes | yes |
| `keymap::State` | the mode (normal, insert, visual, visual line), the keys waiting, the count, the column a vertical motion keeps, the last change (for `.`) | yes | normal, insert, select | one mode |

What differs is the **grammar**, one file each:

- **Vim** (`keymap::vim`): verb then object. `[count] [operator] [count] motion`, or a text object after an operator; an operator doubled works on lines (`dd`); visual mode selects first, then the operator acts.
- **Helix** (planned): object then verb. Every motion selects; `d`, `c`, `y` act on the selection at once; `x` selects a line; several selections. Its motions and objects are Vim's, its grammar is visual mode's: most of it is there once Vim is.
- **Emacs** (planned): no modes; chords (`C-f`, `M-f`, `C-x C-s`) run motions and edits; the mark (`C-Space`) and the region; the kill ring (`C-k`, `C-y`, `M-y`). Its chords are a table over the same motions and edits, with `C-x` as a waiting key.

## Vim: what works, and what is next

Done, first layer (2026-11-10):

- **Modes:** normal, insert (`i` `a` `I` `A` `o` `O`), visual and visual line (`v` `V`, `o` swaps the ends), `<Esc>` back to normal (the caret steps back one character, as in Vim).
- **Motions,** with counts: `h` `j` `k` `l` and the arrows, `w` `W` `b` `B` `e` `E` `ge`, `0` `^` `$`, `gg` `G` (with a count: that line), `f` `F` `t` `T` and `;` `,`, `%`, `{` `}`.
- **Operators** `d` `c` `y` `>` `<` `gu` `gU` `g~` with a motion, a text object or doubled (`dd` `cc` `yy` `>>`), and the short ones: `x` `X` `D` `C` `Y` `s` `S` `r` `~` `J`.
- **Text objects:** `iw` `aw` `iW` `aW`, `i"` `a"` `i'` `a'`, ``i` `` ``a` ``, `i(` `a(` `ib` `ab`, `i[` `a[`, `i{` `a{` `iB` `aB`, `i<` `a<`, `ip` `ap`.
- **Registers:** `"a` to `"z` (an upper-case name adds to it), `""`, `"0` (the last yank), `"+` and `"*` (the clipboard); `p` `P` by characters or by lines as the text was taken.
- **Undo and repeat:** `u`, `<C-r>`, `.` (the last change, with what was typed in insert mode after it).
- **The window:** a block caret in normal and visual modes, the mode and the waiting keys in the status bar.

Done, second layer (2026-11-10):

- **Search:** `/` `?` with Vim's patterns (`vim::pattern`: `\(…\)`, `\|`, `\<…\>`, `\c`; parentheses and `+` are plain characters, as in Vim), `n` `N` `*` `#`, with counts; round the note's end; as an operator's motion (`d/foo<CR>`). The line being typed shows in the status bar.
- **The command line:** `:{n}`, `:w`, `:q`, `:wq` (`:x`), `:s/…/…/[g][i]` with `&` and `\1`, `\r`; `:d`, `:y`, `:noh`; ranges `%`, `.`, `$`, `5`, `.,+2`, `'a`, `'<,'>` (`:` from visual mode starts with it).
- **Marks:** `m{a-z}`, `'a` (the line) and `` `a `` (the place), as motions for operators; `''` and ``` `` ``` back before the last jump; `gv` the last visual selection.
- **Macros:** `q{a-z}` … `q` (`qA` adds), `@a`, `@@`, `@:`; what insert mode typed is recorded. A macro may call another, eight deep; one `keys.press` runs at most 100,000 keys, replays included.
- **`<C-d>` `<C-u>`:** half the rows the window shows.

Done, third layer (2026-11-10):

- **Jumps:** `<C-o>` and `<C-i>` (also `<Tab>`) through the places jumped from (`G`, `gg`, `%`, `{`, `}`, searches, marks, `H` `M` `L`), a list per tab of at most 100.
- **The screen:** `H` `M` `L` and `gj` `gk` go by what the window shows. The window tells the engine at each frame (`keymap::Screen`: the lines in view, the rows on screen around the caret, found by the editor's own Up and Down); from the command line, `gj` and `gk` are `j` and `k`, and `H` says no window shows the note.
- **Replace mode:** `R` types over the characters (adds past the line's end); Backspace puts back what was typed over; a count and `.` type over again.
- **Visual block:** `<C-v>` (or `<C-q>`, Vim's own other key: Mod+V pastes), shown as a selection on each line (the editor's several cursors); `$` to each line's end; `o` `O` the other corners; `d` `y` `c` `r` `~` `u` `U` `>` `<` `J` `p`; `I` and `A` type on every line at `<Esc>`; a block yanked is put back as a block, at the caret's column.
- **Vim's Control keys:** `<C-r>` `<C-d>` `<C-u>` are always Vim's in normal and visual modes; `<C-o>` `<C-i>` `<C-v>` `<C-q>` are Vim's when no Pyrite shortcut holds them (Mod+O opens the Quick Switcher, Mod+I italic, Mod+V pastes, as in Obsidian; taking one off in Settings › Hotkeys leaves Vim its key).

Search highlighting is done (2026-12-14): after `/`, `?`, `*`, `#` or `:s`, the note highlights the matches (`editor span.search-match`, the theme's `--highlight`) until `:nohlsearch`, and `n` shows them again, as CodeMirror's Vim does. Mappings are done (2026-12-14):
- `:map`, `:noremap`, `:unmap` and `:mapclear` work, alone (normal and visual modes) or with `n`, `v` (or `x`) and `i` in front.
- `<Leader>` is `\`, or what `let mapleader` sets.
- `<silent>`, `<buffer>`, `<nowait>` and `<unique>` are taken and change nothing. `<expr>` is refused, because Pyrite runs no Vim script.
- Keys that begin a longer mapping wait for the next key, as with Vim's `notimeout`.
- A count before a mapping's keys goes to what they stand for, and `.` and macros replay the keys mapped.
- A mapping that maps itself forever stops after 50 levels.
- In insert mode, only a character that begins an insert mapping (or follows keys held for one) goes to Vim; other typing goes into the note as before.
- When Vim first takes keys in a vault, it reads the mapping lines of the vault's `.obsidian.vimrc`, the file Obsidian's Vim users keep for the Vimrc Support plugin. It skips the file's other lines (`set`, `exmap`, Vim script). The file is read once per vault and session: a change shows after the vault is opened again.

Next, when Vim is taken up again: `gR`; `exmap` (Obsidian's commands under a key). Then, later (owner's decision): **Helix**, then **Emacs**, on these parts.

Known limits:

- An insert after a change (`cwfoo<Esc>`) is two steps of undo (the change, then the typing), where Vim makes one.
- `j` and `k` go by the note's lines (`gj` `gk` by the rows on screen); with a count, `gj` goes the first row on screen, then by lines.
- Block columns are characters: a tab is one column (Vim counts the columns it fills), and wide characters (CJK) one each.
- In replace mode a line break is added, never typed over, and Backspace stops at it.
- Counts are capped (`keymap::MAX_COUNT`), as a hostile caller could ask for a billion.
- Marks stay where they were set when lines are added or removed above them (Vim moves them).
- In normal mode `<C-d>` is Vim's (half a page): the editor's Mod+D (add the next occurrence) works in insert mode.
- A macro records the keys pressed and what insert mode typed, not the caret's moves inside insert mode.
