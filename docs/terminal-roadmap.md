# Terminal: the roadmap to finish it

> **Last reviewed:** 2026-12-14 · **Last updated:** 2026-12-14 · **Change:** minor (the weekend's work reviewed; T3 looked at) · **Target:** Obsidian 1.8.10

This page is a work order. It is written for a coding agent that did not take part in the work so far: it says what to read, what to do, in what order, how to check each step, and when to stop. The design and the state of the terminal are in [terminal.md](terminal.md); the rules of the repository are in [AGENTS.md](../AGENTS.md). Where this page and AGENTS.md disagree, AGENTS.md wins.

## 0. Before anything

### Read, in this order

1. [AGENTS.md](../AGENTS.md), whole. The rules that matter most here: *Never crash* (no `unwrap`, `expect`, indexing, `unsafe` outside tests), *Text in the user's language* (every new text in the 52 catalogs), *Quality gates*, *Bugs*.
2. [terminal.md](terminal.md), whole, especially « State on 2026-12-12 and what is left ».
3. The code, in this order (about 2,700 lines):
   - `crates/terminal/src/lib.rs` (the `Terminal` type: `spawn`, `offline`, `feed`, `set_wake`, the `Shared` state and its `wake()`), then `input.rs`, `screen.rs`, `shell.rs`, `tests.rs`;
   - `crates/engine/src/terminal.rs` (the tab: `TerminalTab`, `start`, `attach`, `terminal`) and `crates/engine/src/cmd/terminal.rs` (the commands, the settings section);
   - `crates/ui/src/terminal.rs` (the widget, keys, mouse, `terminal_keybar`) and `crates/ui/src/tests_terminal.rs` (the kittest tests and the `offline` helper);
   - `crates/ui/src/bench.rs` (the frame benchmarks, for task T1).

### The branch

```sh
git switch main && git status --short      # only bugs/Programme private 2026-2027.md may show (untracked: leave it)
git switch -c terminal-weekend
```

All the work goes on `terminal-weekend`. Never commit on `main`, never push, never rebase or amend a commit you did not make, never touch the remote.

### The environment

Every shell that builds or runs Pyrite needs this first (two system libraries in the Nix environment clash with the ones the app loads):

```sh
export LD_LIBRARY_PATH=$(echo $LD_LIBRARY_PATH | tr ':' '\n' | grep -vE 'alsa-lib-1.2.16.1|pipewire-1.6.6' | paste -sd:)
```

Scratch files (profiles, screenshots, logs) go under `target/weekend/` (ignored by git), never in `/tmp`, never in the repository's tracked folders:

```sh
W=$PWD/target/weekend; mkdir -p $W
```

### The baseline

Run the gate once before changing anything, and keep its summary:

```sh
cargo xtask ci > $W/ci-baseline.txt 2>&1; tail -15 $W/ci-baseline.txt
```

Every step must say `ok`. If one fails before you changed anything, stop and report it: do not fix unrelated failures.

## Rules for this work

- **One task, one commit** (or two: a refactoring first, then the change). The message starts with the task id: `T1: bench_frames_terminal, a full screen of colour each frame`. The body says what was checked and what was traded (AGENTS.md § *Say what you traded*).
- **The gate before every commit, in a command of its own**: `cargo xtask ci > $W/ci.txt 2>&1; tail -15 $W/ci.txt`. Read the summary. Commit only if every step says `ok`. Never chain `cargo xtask ci && git commit`.
- **Stage files by path** (`git add crates/ui/src/bench.rs docs/performance.md`), never `git add -A` or `git add .`: the owner's untracked file in `bugs/` must never be committed.
- **Two failures, stop** (AGENTS.md § Autonomous protocol, 5): if a fix fails twice, `git checkout` the files of that task, write down `(expected, actual)` and the invariant, and either start that task again from scratch once or skip it and say so in the report.
- **Don't widen the task.** Touch only the files a task names, plus the 52 catalogs when a task adds a text, plus the docs it names. No renaming, no reformatting of code you don't change, no new dependency.
- **Don't decide for the owner.** These are settled and must stay as they are: the key policy (Ctrl+Shift for Pyrite's keys in a terminal, ⌘ on macOS; Ctrl+W, Ctrl+P, Ctrl+C go to the program); no command that types into a terminal (no `terminal.write`, on purpose: agents must not run programs through it); terminals in a new tab from the palette; the close and quit confirmations.
- **Isolated runs.** When you start the app or `pyrite-cli`, always set `PYRITE_PROFILE_DIR`, `PYRITE_CACHE_DIR` and `XDG_CACHE_HOME` to folders under `$W` (see *Seeing the window*). Without them, the run writes into the owner's own profile and vault list.
- **No Obsidian.** Nothing in this roadmap needs it; don't start it.
- **Report only what you checked.** A screenshot you could not look at is « taken, not looked at », not « looks fine ».

## Seeing the window (for T2, T3, T4)

The app runs in a virtual screen (`Xvfb`), driven through its control channel; a screenshot is a copy of Xvfb's frame buffer converted by `ffmpeg`. Set it up once per shell:

```sh
W=$PWD/target/weekend; mkdir -p $W/profile $W/cache $W/xdg $W/fb $W/vault $W/shots
printf '# Notes\n\nA note.\n' > $W/vault/Note.md
Xvfb :79 -screen 0 1300x820x24 -fbdir $W/fb -nolisten tcp > $W/xvfb.log 2>&1 & echo $! > $W/xvfb.pid
export PYRITE_PROFILE_DIR=$W/profile PYRITE_CACHE_DIR=$W/cache XDG_CACHE_HOME=$W/xdg DISPLAY=:79 LIBGL_ALWAYS_SOFTWARE=1
unset WAYLAND_DISPLAY
shot() { cp $W/fb/Xvfb_screen0 $W/x.xwd && ffmpeg -v error -y -f image2 -c:v xwd -i $W/x.xwd $W/shots/$1.png; }
cargo build -p pyrite
target/debug/pyrite --vault $W/vault --control 7981 > $W/app.log 2>&1 & echo $! > $W/app.pid
```

Commands go to the running window through the control channel ([control-protocol.md](control-protocol.md)). Save this as `$W/ctl.py`; each argument is `command.id {json params}`:

```python
import json, os, socket, sys
port = 7981
key = open(os.path.join(os.environ["PYRITE_PROFILE_DIR"], f"control-key.local-{port}")).read().strip()
f = socket.create_connection(("127.0.0.1", port)).makefile("rw")
for i, arg in enumerate(sys.argv[1:]):
    cmd, _, params = arg.partition(" ")
    req = {"id": i, "key": key, "method": "engine.execute", "params": {"command": cmd, "params": json.loads(params or "{}")}}
    f.write(json.dumps(req) + "\n"); f.flush()
    print(f.readline().strip()[:300])
```

Examples: `python3 -I $W/ctl.py 'terminal.open {}'`; the themes: `'appearance.setScheme {"scheme": "light"}'`, `'appearance.setScheme {"scheme": "dark"}'`, `'appearance.setTheme {"builtin": "nocturne"}'`, `'appearance.setTheme {"builtin": "ember"}'`, and `'appearance.setTheme {}'` to go back to the default theme. Wait a second or two after a command before `shot NAME`. To type into the terminal, use `xdotool type --delay 30 'htop'` and `xdotool key Return` (the window must have the focus: `xdotool search --name Pyrite windowactivate` first). To click, `xdotool mousemove X Y click 1`.

On 2026-12-12 the settings were opened at Settings › Terminal by running `terminal.setColor {}` through the channel; if that doesn't open them, run `workspace.openSettings {}` and click « Terminal » in the settings' list with `xdotool`.

When done: `kill $(cat $W/app.pid) $(cat $W/xvfb.pid)`, and check with `ps -eo pid,cmd | grep -E 'Xvfb :79|target/debug/pyrite'` that nothing is left.

If you cannot look at images yourself, still take every screenshot the task lists, name them as it says, and list them in your report as « not looked at »: the owner will look.

## The tasks, in order

Take them in this order: each one is smaller and safer than the next. Stop at the first one you can't finish cleanly and write the report (§ *At the end*).

### T1. The terminal's frame benchmark (done, commit 24acb8d)

**Why.** Every view of Pyrite has its frame time measured (AGENTS.md § Quality gates, *Performance*); the terminal doesn't yet.

**Files.** `crates/ui/src/bench.rs`, `docs/performance.md`, `docs/terminal.md`, `CHANGELOG.md`.

**What to write.** An ignored test `bench_frames_terminal` in `crates/ui/src/bench.rs`, modelled on `bench_frames_chat` (same file):

1. A vault in a temporary folder of one note (as `bench_frames_chat` does), `Window::new(s)`, then `w.run("terminal.open", json!({}))`.
2. Attach a terminal without a program, as `offline()` in `crates/ui/src/tests_terminal.rs` does: take `w.app.session.tab.terminal.clone()`, then `tab.attach(pyrite_terminal::Terminal::offline(&pyrite_terminal::Options::default(), pyrite_terminal::Size::default()))`, and assert that it returned `true`. Run three frames: the window resizes the terminal to its pane.
3. Build one screen of coloured text, once, before timing: 60 lines, each of some 160 characters, cycling through `\x1b[3Xm` (X from 1 to 7), bold `\x1b[1m` every third word, a truecolor run `\x1b[38;2;R;G;Bm` every line, `\x1b[0m` at the end of each line, `\r\n` between lines. A comment says what it imitates (`ls --color`, a compiler's output).
4. Measure and report three rows with `Samples::report(label, FRAME)`:
   - `terminal: idle frame (a full screen)`: 60 frames with nothing new;
   - `terminal: a full screen written each frame`: 60 frames, each preceded by `feed` of the whole screen (the worst case: `cat` of a big file);
   - `terminal: scrolling the history (10,000 lines)`: feed 10,000 lines first, then 60 frames each with `wheel(120.0)` (the helper of the same file) over the terminal.
5. Clean the temporary folder at the end.

**Check.**

```sh
cargo xtask bench bench_frames_terminal
```

It prints the three rows. Each must be under the 16 ms budget; if one is over, do not optimize in this task: write the number down and go on (it becomes a finding in the report).

**Docs.** In `docs/performance.md`, the table under « Frame | 2026-12-12 » (around line 65): add the three rows, with the median, in the same style as the others (`0.4 ms`). If the date of your run is not 2026-12-12, add a column for your date rather than writing under the wrong date. In `docs/terminal.md`, remove item 4 of « Not done » and say in one line where the numbers are. Update both docs' status lines (`Last updated`, `Change: minor (…)`). One row at the top of the table in `CHANGELOG.md` (`| DATE | What landed |`), in the style of the rows below it.

**Commit.** `T1: bench_frames_terminal, a full screen of colour each frame`.

### T2. A hidden terminal asks for no frames (done, commit 7e4028d)

**Why.** A terminal in a tab that is not shown still calls its `Wake` when its program writes, so a background `cargo build` or `tail -f` makes the whole window repaint 60 times a second for nothing (« Known limits » in terminal.md). AGENTS.md: a view never does work for what is not in view.

**The design** (follow it; don't invent another):

- In `crates/terminal/src/lib.rs`, the `Shared` state gets two `AtomicBool`s: `shown` (starts `true`) and `missed` (starts `false`). `Shared::wake()` calls the wake function only when `shown` is true; otherwise it sets `missed` to true and returns.
- A new method `Terminal::set_shown(&self, shown: bool)`: stores it; when it turns `true` and `missed` was true, it clears `missed` and calls the wake once (the screen changed while hidden: one frame to catch up). Its doc comment says why.
- In `crates/ui/src/terminal.rs`: the window knows which terminal tabs it drew this frame (`terminal_pane` is called for each drawn one). Keep the ids drawn this frame in `TerminalViews` (a small `Vec<u64>` or `HashSet<u64>` cleared at the start of each frame), and at the end of the frame call `set_shown(true)` for the terminals drawn and `set_shown(false)` for every other started terminal. Find where the frame starts and ends by reading `App::ui` in `crates/ui/src/lib.rs`; `forget_closed_terminals` shows how to walk the terminal tabs. Call `set_shown` only when the value changes (keep the last value per id in the view): no work per frame per terminal beyond a comparison.
- What still must work in a hidden tab: the close and quit confirmations (they read `runs_a_program`, not the wake), the bell (`take_bell` is read when the tab is drawn again), the title.

**Tests** (write them first; each fails before the change):

- In `crates/terminal/src/tests.rs` (Unix, real `/bin/sh`, like the tests there): spawn a terminal with a wake that counts its calls in an `Arc<AtomicUsize>`; `set_shown(false)`; make the shell print something (`t.text("echo hidden\r", false)` or as the other tests send input); wait as the other tests wait; assert the count did not move; `set_shown(true)`; assert it moved by exactly one.
- In `crates/ui/src/tests_terminal.rs`: two tabs, the terminal one in the background (open a terminal, then `workspace.newTab` or open the note); after a frame, the terminal's `shown` state is false (add a `pub fn shown(&self) -> bool` getter to `Terminal` if needed, with a doc comment); switch back to it; after a frame it is true.

**Check.** `cargo test -p pyrite-terminal` and `cargo test -p pyrite-ui terminal`, then by eye with the Xvfb setup: open a terminal, run `while true; do date; sleep 0.1; done`, switch to the note tab, and check with `top -b -n 2 -d 2 -p $(cat $W/app.pid)` that the app's CPU falls to near zero (write both numbers, terminal shown and hidden, in the commit body).

**Docs.** terminal.md: remove « A hidden terminal's output still asks for frames » from « Known limits » and say in « How it is built » (the paragraph about `Wake`) that a hidden terminal's wake waits until it is shown. Status line. CHANGELOG row.

**Commit.** `T2: a hidden terminal's output asks for no frames`.

### T3. Settings › Terminal and full-screen programs, looked at (screenshots: commit 6b8be58; looked at on 2026-12-14)

The weekend's agent took the screenshots without reading them. Looked at on 2026-12-14, in review: Settings › Terminal is right in the four themes and in French; `htop` reads well in the four themes, and a click on its header sorts by that column; a terminal in a window of its own runs and takes input. `vim` had not started in the weekend's shots (not on the shell's `PATH`); run again on 2026-12-14 with `:set mouse=a`, a click put its cursor on the line clicked. Found then: the box-drawing, block and braille characters that `htop`, `btop`, `tmux` and the like draw with are mostly missing from the bundled monospace font (boxes instead), and full blocks leave gaps between cells.

**Why.** The settings section was checked only by a test, and no full-screen or mouse-driven program was tried in the window (terminal.md, « Not done » 1 and 2).

**Steps.** With the Xvfb setup:

1. Settings › Terminal in each of the four themes (light, dark, Nocturne, Ember): `shot settings-light`, `settings-dark`, `settings-nocturne`, `settings-ember`. Scroll the section if it is taller than the window and take `…-2` shots.
2. Look at each (or list them as « not looked at »): every row has its label and its control; nothing overlaps or is cut; the colour rows show their colour; the texts are translated (run the app once with `PYRITE_LANG=fr` and take `settings-fr`: no English left in the section).
3. A terminal with `htop` in each theme: `shot htop-light`… Then click on a column header of htop (`xdotool mousemove … click 1`): htop must sort by it (mouse reporting); `shot htop-click`. Quit with `q`.
4. `vim` (or `vi` if vim is absent) on a scratch file under `$W`: type `:set mouse=a` Enter, write a few lines, click on another line (the cursor must go there), scroll with the wheel (`xdotool click 4` / `click 5`); `shot vim-dark`, `shot vim-click`. Quit with `:q!`.
5. Resize the window while `htop` runs (`xdotool search --name Pyrite windowsize 900 600`): htop must redraw at the new size; `shot htop-resized`.
6. Move the terminal tab to a window of its own (`workspace.moveToWindow {}` through the channel, or its menu): the terminal must keep running and stay usable there; `shot separate-window`.

**What to fix.** Only what the screenshots show to be broken in the terminal's own code (`crates/ui/src/terminal.rs`, the settings rows in `crates/engine/src/cmd/terminal.rs`, the `--terminal-*` variables in `crates/style/src/default.css` and the built-in themes). Each fix gets a kittest test in `tests_terminal.rs` when one can show it (a row drawn, a colour, a size), and a screenshot after. Anything outside those files, or any fix that would take more than an hour: don't do it, describe it in the report (what you did, what you saw, what you expected, the screenshot's name).

**Docs.** terminal.md: items 1 and 2 of « Not done » become what was seen (one line each, with the date), what is still open stays. If nothing needed fixing, the commit holds only the docs. CHANGELOG row only if something was fixed.

**Commit.** `T3: Settings › Terminal and full-screen programs, seen in four themes` (plus `T3: fix …` commits before it for each fix).

### T4. Android: the build and the key row (partly done, commit 58acdfb: check and APK, key row not seen)

Why the key row is not seen: no touch input was driven on the emulator and no screenshot of the row was read, so the row, Esc, Ctrl+c and the arrows are unchecked.

**Why.** The terminal crate joined after the last Android build; the special-keys row (`terminal_keybar`) has never been seen (terminal.md, « Not done » 3). The owner uses Android only in portrait, on a Pixel 9 Pro.

**Steps.**

1. The check build, light (no full SDK download): `nix develop path:nix/android#check --command cargo xtask android --check`. It must pass. If it fails in `pyrite-terminal` or `alacritty_terminal` (a Unix call Android's libc lacks), fix it in `crates/terminal` with a `#[cfg(target_os = "android")]` branch that keeps the other systems as they are, and explain in the commit.
2. The APK for the emulator: `nix develop path:nix/android --command cargo xtask android --abi x86_64`. Read [android.md](android.md) § *Build and install* first: the SDK may already be unpacked under `~/.cache/pyrite-android-sdk` (check `ls ~/.cache/pyrite-android-sdk`), which avoids the 6 GB download; the root disk is small, so never let Nix unpack the NDK into `/tmp`.
3. If the emulator is there (`~/.cache/pyrite-android-sdk/emulator`, the AVD under `~/.cache/pyrite-android-sdk/avd`), start it without a window as android.md § *The emulator* says, install the APK with `adb install -r`, open a terminal from the palette, and take screenshots with `adb exec-out screencap -p > $W/shots/android-terminal.png`: the key row must show in place of the mobile toolbar; tap Esc, Ctrl then `c`, the arrows, and check the shell reacts (`android-keys.png`). Portrait only.
4. If the emulator cannot start, stop this task after step 2 and say so: the owner will try the APK on the phone.

**Docs.** android.md: a short section « The terminal » (what runs: `/system/bin/sh`; the key row; what was seen and on what, with the date). terminal.md: item 3 of « Not done » updated. Status lines. CHANGELOG row if code changed.

**Commit.** `T4: Android builds with the terminal; its key row seen on the emulator` (or `…; not yet seen`, honestly).

### T5. The documents, and the report (done, this commit)

1. terminal.md: « State on 2026-12-12 and what is left » becomes « State on DATE and what is left », with what each task changed; keep what is still open, in order.
2. This page: tick each task done (`### T1. … (done, commit abc1234)`), and write under each one not done why.
3. `cargo xtask ci`, read it, commit `T5: terminal docs after the weekend's work`.
4. Write the report (below) as the last message to the owner, in French.

## Not for this weekend

These need the owner, other machines or a decision; don't start them:

- **macOS and Windows** (« Not done » 5): no toolchain for them on this machine. They will be built by GitHub's CI (`.github/workflows/ci.yml`) once the owner pushes; don't push to find out.
- **Ctrl+V with an empty clipboard sends nothing to the program.** The cause is in `egui-winit` 0.36: on Ctrl+V it asks the clipboard and, when it is empty, sends neither a `Paste` event nor the key itself, so the window never learns the key was pressed. No clean fix inside Pyrite; leave it in « Known limits ».
- **Italic falls back to upright** when the font has no italic face: a font question, not the terminal's.
- **The owner's open questions** (terminal.md, « Known limits »): Close others also discarding new notes; vault switch, reload and Load Layout ending terminals without asking when run from the command line or an agent. Leave them as they are.
- **Any new feature** (split panes inside a terminal, tabs of terminals, profiles, a terminal on the web, `terminal.write`).

## At the end: the report

The last message, in French, for the owner, with:

- the branch and its commits (`git log --oneline main..terminal-weekend`);
- for each task: done, partly done or not done, and what was checked (test names, benchmark numbers, the gate's summary);
- the screenshots under `target/weekend/shots/`, each with « looked at » or « not looked at »;
- what you traded or left open, and anything that surprised you;
- the state of the tree: `git status --short` (only the owner's file in `bugs/` untracked) and no `Xvfb`, `pyrite` or emulator process left running.
