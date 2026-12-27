//! The emulation fed by hand (everywhere), and real programs in a real PTY (Unix).

use super::*;

fn small() -> Size {
    Size::new(20, 4, 8, 16)
}

fn options(scrollback: usize) -> Options {
    Options { scrollback, ..Options::default() }
}

#[test]
fn text_lands_in_the_grid_and_colours_resolve() {
    let t = Terminal::offline(&options(100), small());
    let palette = Palette { foreground: [1, 2, 3], ..Palette::default() };
    t.set_palette(palette);
    t.feed(b"plain \x1b[31mred\x1b[0m\r\nnext");
    let s = t.screen();
    assert_eq!(s.text(), vec!["plain red", "next", "", ""]);
    let runs = &s.rows[0];
    assert_eq!(runs[0].text, "plain ");
    assert_eq!(runs[0].look.fg, [1, 2, 3]);
    let red = runs.iter().find(|r| r.text.starts_with("red")).unwrap();
    assert_eq!((red.col, red.look.fg), (6, palette.ansi[1]));
    assert_eq!(s.cursor.map(|c| (c.line, c.col)), Some((1, 4)));
}

#[test]
fn attributes_inverse_and_true_colour_are_kept() {
    let t = Terminal::offline(&options(0), small());
    t.feed(b"\x1b[1;3;4mB\x1b[0m\x1b[7mI\x1b[0m\x1b[38;2;10;20;30mT");
    let row = &t.screen().rows[0];
    let p = Palette::default();
    assert!(row[0].look.bold && row[0].look.italic && row[0].look.underline);
    assert_eq!((row[1].look.fg, row[1].look.bg), (p.background, p.foreground), "inverse swaps");
    assert_eq!(row[2].look.fg, [10, 20, 30]);
}

#[test]
fn a_wide_character_covers_two_cells_in_a_run_of_its_own() {
    let t = Terminal::offline(&options(0), small());
    t.feed("a漢b".as_bytes());
    let row = &t.screen().rows[0];
    let wide = row.iter().find(|r| r.text == "漢").unwrap();
    assert_eq!((wide.col, wide.cells), (1, 2));
    assert_eq!(row.iter().find(|r| r.text.starts_with('b')).map(|r| r.col), Some(3));
}

/// Box lines, blocks and braille are drawn by the window, cell by cell: they make runs of their
/// own, between the font's text, in the same colours.
#[test]
fn drawn_characters_make_runs_of_their_own() {
    let t = Terminal::offline(&options(10), small());
    t.feed("ab─┼█⣿cd".as_bytes());
    let s = t.screen();
    let runs: Vec<(usize, &str, bool)> = s.rows[0].iter().map(|r| (r.col, r.text.trim_end(), r.drawn)).collect();
    assert_eq!(runs, vec![(0, "ab", false), (2, "─┼█⣿", true), (6, "cd", false)]);
    assert_eq!(s.text()[0], "ab─┼█⣿cd");
}

/// A character outside ASCII may come from another font, of another width than the cell: it
/// has a run of its own, so that what follows it stays on its cells; a combining mark stays
/// with its letter.
#[test]
fn a_character_outside_ascii_has_a_run_of_its_own() {
    let t = Terminal::offline(&options(10), small());
    t.feed("é◆ab e\u{301}x".as_bytes());
    let s = t.screen();
    let runs: Vec<(usize, &str)> = s.rows[0].iter().map(|r| (r.col, r.text.trim_end())).collect();
    assert_eq!(runs, vec![(0, "é"), (1, "◆"), (2, "ab e\u{301}"), (6, "x")]);
}

#[test]
fn the_history_scrolls_and_typing_comes_back_to_the_bottom() {
    let t = Terminal::offline(&options(100), small());
    for i in 0..10 {
        t.feed(format!("line {i}\r\n").as_bytes());
    }
    assert_eq!(t.screen().text()[0], "line 7");
    t.scroll(3);
    let s = t.screen();
    assert_eq!((s.scrolled, s.text()[0].as_str()), (3, "line 4"));
    assert!(s.cursor.is_none(), "the cursor is below the view");
    t.text("x", false);
    assert_eq!(t.screen().scrolled, 0);
}

#[test]
fn a_selection_gives_its_text() {
    let t = Terminal::offline(&options(0), small());
    t.feed(b"hello world\r\nsecond");
    t.select(SelectKind::Cells, 0, 6, false);
    t.extend_selection(1, 2, true);
    assert_eq!(t.selected_text().as_deref(), Some("world\nsec"));
    t.select(SelectKind::Words, 0, 1, false);
    assert_eq!(t.selected_text().as_deref(), Some("hello"));
    t.clear_selection();
    assert_eq!(t.selected_text(), None);
}

#[test]
fn resizing_relays_the_lines_out() {
    let t = Terminal::offline(&options(0), small());
    t.resize(Size::new(10, 3, 8, 16));
    let s = t.screen();
    assert_eq!((s.cols, s.rows.len()), (10, 3));
    // Sizes are input: the view stays within bounds.
    t.resize(Size::new(u16::MAX, 0, 0, 0));
    assert_eq!(t.size(), Size::new(MAX_COLS, 2, 1, 1));
}

#[test]
fn the_title_and_the_bell_reach_the_window() {
    let t = Terminal::offline(&options(0), small());
    assert_eq!(t.title(), None);
    t.feed(b"\x1b]0;my title\x07\x07");
    assert_eq!(t.title().as_deref(), Some("my title"));
    assert!(t.take_bell());
    assert!(!t.take_bell(), "taken");
}

#[test]
fn a_terminal_without_a_program_runs_nothing() {
    let t = Terminal::offline(&options(0), small());
    assert!(!t.alive() && !t.runs_a_program());
    assert!(!t.mouse(Button::Left, MouseAction::Press, 0, 0, Mods::default()), "no program asked for the mouse");
    // Keys go nowhere, without failing.
    assert!(t.key(Key::Enter, Mods::default()));
}

#[cfg(unix)]
mod pty {
    use std::time::{Duration, Instant};

    use super::*;

    /// On FreeBSD, what a program writes is lost when it ends within the instant it is started in
    /// ([`open_pty`]): a script stays a moment there.
    fn lasting(arg: &str) -> String {
        let is_script = cfg!(target_os = "freebsd") && arg.contains(' ');
        if is_script { format!("trap 'sleep 0.2' EXIT; {arg}") } else { arg.to_string() }
    }

    fn run(program: &str, args: &[&str]) -> Terminal {
        let options = Options {
            program: Some(program.into()),
            args: args.iter().map(|a| lasting(a)).collect(),
            scrollback: 100,
            ..Options::default()
        };
        Terminal::spawn(&options, small(), Arc::new(|| {})).unwrap()
    }

    /// Wait (at most 10 s) until `done` holds.
    fn wait(t: &Terminal, done: impl Fn(&Terminal) -> bool) {
        let start = Instant::now();
        while !done(t) {
            assert!(start.elapsed() < Duration::from_secs(10), "timed out: {:?}", t.screen().text());
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_program_writes_to_the_grid_then_ends() {
        let t = run("/bin/sh", &["-c", "printf 'hello \\033[32mgreen\\033[0m'; exit 3"]);
        wait(&t, |t| !t.alive());
        assert_eq!(t.exit_code(), Some(3));
        let s = t.screen();
        assert_eq!(s.text()[0], "hello green");
        let green = s.rows[0].iter().find(|r| r.text.starts_with("green")).unwrap();
        assert_eq!(green.look.fg, Palette::default().ansi[2]);
    }

    /// The window holds the screen while the program writes its last words and ends.
    #[test]
    fn what_a_program_wrote_last_is_shown_even_when_the_window_was_reading() {
        let t = run("/bin/sh", &["-c", "sleep 0.2; printf 'last words'"]);
        {
            let _reading = t.term.lock();
            std::thread::sleep(Duration::from_millis(600));
        }
        wait(&t, |t| !t.alive());
        assert_eq!(t.screen().text()[0], "last words");
    }

    #[test]
    fn what_is_typed_reaches_the_program() {
        let t = run("/bin/sh", &["-c", "read line; printf 'got:%s' \"$line\""]);
        t.text("abc", false);
        t.key(Key::Enter, Mods::default());
        wait(&t, |t| t.screen().text().iter().any(|l| l.contains("got:abc")));
    }

    #[test]
    fn the_program_learns_the_size_and_its_changes() {
        let t = run("/bin/sh", &["-c", "stty size; read _; stty size"]);
        wait(&t, |t| t.screen().text()[0] == "4 20");
        t.resize(Size::new(30, 6, 8, 16));
        t.key(Key::Enter, Mods::default());
        wait(&t, |t| t.screen().text().iter().any(|l| l == "6 30"));
    }

    #[test]
    fn a_program_in_the_foreground_is_seen_and_ends_with_the_terminal() {
        let t = run("/bin/sh", &["-i"]);
        wait(&t, |t| t.screen().text().iter().any(|l| !l.is_empty()));
        assert!(t.alive());
        assert!(!t.runs_a_program(), "the shell waits at its prompt");
        t.text("sleep 30\r", false);
        wait(&t, Terminal::runs_a_program);
        // Ctrl+C interrupts it: the shell has the foreground again. (Pressed until it does: the program has the
        // foreground an instant before it is started, when the shell still ignores the key for it.)
        wait(&t, |t| {
            t.key(Key::Char('c'), Mods { ctrl: true, ..Mods::default() });
            !t.runs_a_program()
        });
        assert!(t.alive());
    }

    #[test]
    fn the_working_folder_and_the_environment_are_the_options() {
        let dir = std::env::temp_dir();
        let options = Options {
            program: Some("/bin/sh".into()),
            args: vec!["-c".into(), lasting("printf '%s|%s|%s' \"$PWD\" \"$PYRITE_TEST\" \"$TERM\"")],
            cwd: Some(dir.clone()),
            env: vec![("PYRITE_TEST".into(), "yes".into())],
            ..Options::default()
        };
        let t = Terminal::spawn(&options, Size::new(200, 4, 8, 16), Arc::new(|| {})).unwrap();
        wait(&t, |t| !t.alive());
        let line = t.screen().text()[0].clone();
        let dir = dir.canonicalize().unwrap();
        assert!(line.ends_with("|yes|xterm-256color"), "{line}");
        let pwd = std::path::Path::new(line.split('|').next().unwrap()).canonicalize().unwrap();
        assert_eq!(pwd, dir);
    }

    #[test]
    fn terminals_opened_at_the_same_time_all_start() {
        let open = || std::thread::spawn(|| (0..5).map(|_| run("/bin/sh", &["-c", "echo here"])).collect::<Vec<_>>());
        for thread in [open(), open(), open(), open()] {
            for t in thread.join().unwrap() {
                wait(&t, |t| t.screen().text().iter().any(|l| l == "here"));
            }
        }
    }

    #[test]
    fn a_program_that_cannot_start_says_why() {
        let options = Options { program: Some("/no/such/program".into()), ..Options::default() };
        let e = Terminal::spawn(&options, small(), Arc::new(|| {})).unwrap_err();
        assert!(e.contains("/no/such/program"), "{e}");
    }

    #[test]
    fn output_wakes_the_window() {
        let woken = Arc::new(AtomicBool::new(false));
        let w = Arc::clone(&woken);
        let options = Options {
            program: Some("/bin/sh".into()),
            args: vec!["-c".into(), lasting("echo hi")],
            ..Options::default()
        };
        let t = Terminal::spawn(&options, small(), Arc::new(move || w.store(true, Ordering::Release))).unwrap();
        wait(&t, |t| !t.alive());
        // (Told just after the program's end is.)
        wait(&t, |_| woken.load(Ordering::Acquire));
    }

    /// The window draws this terminal's tab or not: while it doesn't, what its program writes
    /// asks for no frame (a background `cargo build` must not repaint the whole window), and
    /// shows again as the one frame that pays for what was missed.
    #[test]
    fn a_hidden_terminal_asks_for_no_frames_until_it_is_shown_again() {
        use std::sync::atomic::AtomicUsize;

        /// Long enough for the shell to have written a short command's whole output and its
        /// prompt: no wake is in flight when the count is read.
        const SETTLE: Duration = Duration::from_millis(300);

        let calls = Arc::new(AtomicUsize::new(0));
        let w = Arc::clone(&calls);
        let options = Options { program: Some("/bin/sh".into()), args: vec!["-i".into()], ..Options::default() };
        let t = Terminal::spawn(
            &options,
            small(),
            Arc::new(move || {
                w.fetch_add(1, Ordering::AcqRel);
            }),
        )
        .unwrap();
        // Hidden from the start: the shell's own output is missed with the rest.
        t.set_shown(false);
        std::thread::sleep(SETTLE);
        let at = calls.load(Ordering::Acquire);
        t.text("echo hidden\r", false);
        wait(&t, |t| t.screen().text().iter().any(|l| l.contains("hidden")));
        std::thread::sleep(SETTLE);
        assert_eq!(calls.load(Ordering::Acquire), at, "a hidden terminal asked for a frame");
        t.set_shown(true);
        assert_eq!(calls.load(Ordering::Acquire), at + 1, "shown again: what it missed comes back as one frame");
    }
}
