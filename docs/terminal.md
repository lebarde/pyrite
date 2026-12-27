# Terminal

> **Last reviewed:** 2026-12-14 · **Last updated:** 2026-12-27 · **Change:** what a program writes just before it ends is always shown (`last_words.rs`) · **Target:** Obsidian 1.8.10

A terminal in a tab, as the owner decided on 2026-12-12. Obsidian has none of its own (its
community plugins add one); Pyrite's runs the system's shell in a tab like a note's.

## What the owner decided

- A terminal lives in a tab. The empty new-tab page has **Open terminal**, which turns that tab
  into a terminal (`terminal.openHere`). The palette's **Open Terminal** (`terminal.open`) always
  opens a new tab.
- While a program runs there (the shell alive, or a program it started), closing the tab, other
  tabs, the vault or the window asks first: **Cancel** / **Close anyway**. Once the shell has
  ended, nothing is asked.
- Each system's own shell: Linux `$SHELL`; macOS a login shell through `/usr/bin/login`
  (alacritty's default); Windows PowerShell over ConPTY (`pwsh` if found, else `powershell`;
  Settings › Terminal › Shell may name `cmd`); Android `/system/bin/sh`.
- Not on the web: the command is disabled with its reason, and `pyrite-terminal` isn't built for
  wasm32 (a target-gated dependency; `xtask/src/layers.rs` keeps it out of the wasm check).
- Settings › Terminal, each a `terminal.set…` command.
- The emulator is `alacritty_terminal` 0.26 (Apache-2.0).

## How it is built

| Layer | Where | What |
|---|---|---|
| L2 | `crates/terminal` (`pyrite-terminal`, no egui) | the emulator over `alacritty_terminal`: the PTY and its thread, keys and mouse to bytes (`input.rs`), the palette (`palette.rs`), the screen read as runs of cells (`screen.rs`), the system's shell (`shell.rs`); Unix tests on a real `/bin/sh` |
| L5 | `crates/engine/src/terminal.rs`, `cmd/terminal.rs` | the tab kind (`Tab::terminal`, started lazily by the window), the settings (`terminal.json` in the profile folder), the commands, `running_terminals`, the guards of `workspace.closeTab` and `workspace.closeOtherTabs` (`discard`) |
| L6 | `crates/ui/src/terminal.rs` | the widget, the keys, the mouse, the clipboard, the phone's key row; the confirmation in `dialogs.rs` (`Closing`) |

The program starts the first time its tab is drawn, when the window knows how many cells fit;
headless sessions and the engine's tests never start one. Its thread asks for a frame when the
program writes (`Wake`), so a still terminal costs nothing. Only the visible rows are painted,
each row as runs of cells of one look.

**Wake.** Each frame the window tells every started terminal whether it painted its tab
(`Terminal::set_shown`), the tabs it drew being the ones its panes and its windows of their own
show. A hidden tab asks for no frame: what its program wrote is kept as one frame owed, paid when
the tab is drawn again, which shows the whole screen then. A background `cargo build` or a
`tail -f` in a tab nobody sees leaves the window asleep.

**The last words.** On Linux, reading a pseudo-terminal whose program ended fails (`EIO`). `alacritty_terminal` 0.26 then
drops what it had read and not shown yet, when the window was reading the screen at that instant: 40 runs of 14,000
under load lost the end of their output. `last_words.rs` stands between the two and says « nothing to read for now »
instead; the end of the program is told by the system otherwise. It passes on one function that alacritty's trait
declares `unsafe` (the owner's decision of 2026-12-27).

Box-drawing, block and braille characters (U+2500 to U+259F, U+2800 to U+28FF), the triangles of U+25B2 to U+25C5 and Powerline's separators are drawn as shapes measured on the cell (`pyrite_terminal::glyphs`), not taken from the font: frames meet from line to line, blocks leave no seam, and they show even where the font lacks them. Other characters outside ASCII each have a run of their own, at their column, so that a symbol from a fallback font, often of another width, can't push the rest of its line off its cells (added 2026-12-14).

Colours: each one chosen in Settings › Terminal, else the theme's `--terminal-*` variables
(`crates/style/src/default.css`, derived from `--text`, `--background`, `--accent`,
`--selection`, `--text-error` and the `--code-*` colours; documented in `vocab.rs`).

### Keys

While a terminal has the keyboard, its program gets every key (Ctrl+C, Ctrl+W, Escape, Tab, the
arrows, F1–F12…) except Pyrite's own that leave notes alone:

- macOS: the keys with ⌘ (⌘C and ⌘V copy and paste);
- elsewhere: Ctrl+Shift (Ctrl+Shift+C and V copy and paste; Ctrl+Shift with any of Pyrite's Ctrl
  shortcuts runs it: Ctrl+Shift+P the palette, Ctrl+Shift+W closes the tab, Ctrl+Shift+O finds a
  note), Ctrl+Tab and Ctrl+Page Up / Page Down (the tabs), F11 (full screen).

Shortcuts that edit a note or move its caret are never run from a terminal. egui-winit turns
Ctrl+C, Ctrl+X and Ctrl+V into Copy, Cut and Paste events: without Shift, they become ^C, ^X and
^V for the program.

### Mouse

A press selects (two in a row: words; three: lines), a drag extends, Shift+click extends; the
wheel scrolls the history, or sends arrows to a full-screen program without mouse reporting, or
goes to a program that asked for the mouse (Shift held: Pyrite's selection instead). A right
click: Copy, Paste.

## State on 2026-12-12 and what is left

The work order to finish it, for an agent new to it: [terminal-roadmap.md](terminal-roadmap.md).

Done and committed (Terminal 1/4 to 3/4):

- The crate, its Unix PTY tests; the layer table (AGENTS.md, `docs/architecture.md`).
- The engine: commands, tab kind, settings (all of them honoured by the window), close guards.
- The window: the widget (runs, cursor shapes and blink, underline, strike, wide characters,
  selection, visual bell, the « The program ended » line, the start error), keys, mouse,
  clipboard, OSC 52 copies, focus reporting, resize with the pane, the empty tab's button, the
  close and quit confirmations, terminals in other panes drawn and clickable.
- Translations in the 52 catalogs; kittest tests (`crates/ui/src/tests/terminal.rs`, real
  `/bin/sh` on Unix).
- Seen on Xvfb in the light, dark, Nocturne and Ember themes (demo script printing the 16
  colours, truecolor, bold, underline, `ls --color`): readable in all four after the light
  scheme's whites were darkened. CJK showed as boxes: the test machine's fonts, not the widget
  (the cells are the right width).
- The frame benchmark `bench_frames_terminal` (`crates/ui/src/bench.rs`): a full screen of
  colour, 0.3 ms a frame idle, written whole at each frame, and scrolling a 10,000-line
  history — the medians are in [performance.md](performance.md).

What the weekend of 2026-12-12 changed (branch `terminal-weekend`, one commit per task, the
roadmap in [terminal-roadmap.md](terminal-roadmap.md)):

- T1 (commit 24acb8d): `bench_frames_terminal` written and run: 0.32, 0.31 and 0.33 ms a frame,
  all under 16 ms; the rows are in [performance.md](performance.md).
- T2 (commit 7e4028d): a hidden terminal asks for no frames. Measured on Xvfb with a
  `while true; do date; sleep 0.1; done` in the shown tab: the app's CPU 23 %; in a hidden tab
  0.0 %.
- T3 (commit 6b8be58): screenshots taken, not looked at: Settings › Terminal in the four themes
  and in French; `htop` in the four themes, a click on a column header, a resize to 900 × 600;
  `vim` with `mouse=a`, a click and the wheel; a terminal in a window of its own. No fix made.
- T4 (commit 58acdfb): `cargo xtask android --check` passes; the x86_64 APK builds and installs
  on the emulator. The special-keys row was not seen: no touch input was driven on the emulator.

Not done, in the order to take them up:

1. **UI polish**: a tab moved to a window of its own cannot be moved back by a command; italic falls back to upright when the font has no italic; Ctrl+V with an empty system clipboard sends nothing (egui-winit emits no Paste event then). Looked at on 2026-12-14 (the weekend's screenshots, under `target/weekend/shots/`, and `vim` run again): Settings › Terminal in the four themes and in French; `htop` in the four themes, a click on its header sorting the column, a resize; `vim` with `mouse=a`, a click moving its cursor; a terminal in a window of its own.
2. **Android**: the special-keys row (Esc, Tab, Ctrl, Alt held for the next key, the arrows) is
    wired in the mobile toolbar's place (`terminal_keybar`, shown on a touch screen) but was never
    seen on a device. State on 2026-12-12 (T4): `cargo xtask android --check` passes and the x86_64
    APK builds and installs on the emulator; the palette could not be driven blind, so the key row
    is still not seen. `/system/bin/sh` and the soft keyboard's events in the terminal need trying
    on the Pixel (portrait only). See docs/android.md, « The terminal ».
3. **macOS and Windows** were never built or run: Option as Meta, ⌘ keys, ConPTY, the
   `pwsh`/`powershell` choice. On Windows, `runs_a_program` is false (only "alive" is known),
   which is enough for the confirmations.

Known limits:

- Opening another vault, Reload the Vault and Load Layout ask first in the window; through the
  command line or an agent they end the terminals silently.
- Confirming Close others also passes `discard`, which drops other tabs' unsaved new notes too
  (the engine has one flag for both).
- `alacritty_terminal` exits the process if the PTY's resize ioctl fails (its `die!`); not seen.
- On FreeBSD, a program that ends about a millisecond after it starts may show nothing: the system throws away what it wrote while Pyrite still holds its end of the terminal. A shell never does that.
- No command writes to a terminal (`terminal.write`): agents can't type in one, on purpose.
