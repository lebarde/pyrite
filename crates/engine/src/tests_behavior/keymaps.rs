//! Keymaps: Vim's keys as Vim does them (its documentation is the reference: Obsidian's Vim
//! mode is CodeMirror's emulation of it). Each test writes the note with `|` where the caret
//! is, before and after the keys.

use super::*;
use pyrite_model::Pos;

/// A session in Vim's normal mode on `text`, the caret where `|` is.
fn vim(text: &str) -> Session {
    let (row, line) = text.lines().enumerate().find(|(_, l)| l.contains('|')).expect("a | for the caret");
    let off = line.find('|').unwrap();
    let mut s = Session::new(Document::from_text(&text.replacen('|', "", 1)).unwrap());
    s.run("editor.setKeymap", &json!({"keymap": "vim"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": row, "off": off}})).unwrap();
    s
}

fn press(s: &mut Session, keys: &str) -> serde_json::Value {
    s.run("keys.press", &json!({"keys": keys})).unwrap_or_else(|e| panic!("{keys}: {e}"))
}

/// The note with `|` at the caret.
fn shown(s: &Session) -> String {
    let caret = s.tab.sel.focus;
    let mut lines: Vec<String> = s.tab.doc.blocks.iter().map(|b| b.text.clone()).collect();
    if let Some(l) = lines.get_mut(caret.block) {
        l.insert(caret.off, '|');
    }
    lines.join("\n")
}

/// `keys` on `before` gives `after`.
#[track_caller]
fn check(before: &str, keys: &str, after: &str) {
    let mut s = vim(before);
    press(&mut s, keys);
    assert_eq!(shown(&s), after, "{keys:?} on {before:?}");
}

#[test]
fn vim_motions_move_by_characters_words_and_lines() {
    check("|one two three", "w", "one |two three");
    check("|one two three", "2w", "one two |three");
    check("one |two three", "e", "one tw|o three");
    check("one two |three", "b", "one |two three");
    check("one two |three", "0", "|one two three");
    check("  one |two", "^", "  |one two");
    check("|one two", "$", "one tw|o");
    check("o|ne\ntwo\nthree", "j", "one\nt|wo\nthree");
    check("one\ntwo\nthr|ee", "gg", "|one\ntwo\nthree");
    check("|one\ntwo\nthree", "G", "one\ntwo\n|three");
    check("|one\ntwo\nthree", "2G", "one\n|two\nthree");
    check("|a, b, c", "f,", "a|, b, c");
    check("|a, b, c", "f,;", "a, b|, c");
    check("|a, b, c", "t,", "|a, b, c");
    check("|(a [b])", "%", "(a [b]|)");
    check("|one\n\ntwo", "}", "one\n|\ntwo");
    check("|abc", "10l", "ab|c");
}

#[test]
fn vim_keeps_the_column_through_short_lines() {
    check("long li|ne\nab\nlong line", "jj", "long line\nab\nlong li|ne");
    check("lo|ng\nlonger line", "$j", "long\nlonger lin|e");
}

#[test]
fn vim_operators_take_motions_objects_and_lines() {
    check("|one two three", "dw", "|two three");
    check("|one two three", "d2w", "|three");
    check("one |two three", "de", "one | three");
    check("one |two\nnext", "dw", "one| \nnext");
    check("one t|wo three", "diw", "one | three");
    check("one t|wo three", "daw", "one |three");
    check("say \"h|ello\" now", "di\"", "say \"|\" now");
    check("f(a, |b)", "da(", "|f");
    check("one\nt|wo\nthree", "dd", "one\n|three");
}

#[test]
fn vim_dd_on_the_last_line_takes_the_break_before() {
    check("one\nt|wo", "dd", "|one");
    check("one\nt|wo\nthree", "2dd", "|one");
    check("|only", "dd", "|");
}

#[test]
fn vim_change_enters_insert_mode_and_dot_repeats_it() {
    let mut s = vim("|one two three");
    let after = press(&mut s, "cwnew<Esc>");
    assert_eq!(after["mode"], "normal");
    assert_eq!(shown(&s), "ne|w two three", "cw stops at the word's end; Esc steps back");
    press(&mut s, "w.");
    assert_eq!(shown(&s), "new ne|w three");
    check("one |two three", "ce", "one | three");
    check("one\n  t|wo\nthree", "ccx<Esc>", "one\n  |x\nthree");
    check("ab|cd", "C!<Esc>", "ab|!");
    check("ab|cd", "sX<Esc>", "ab|Xd");
}

#[test]
fn vim_short_commands() {
    check("ab|cd", "x", "ab|d");
    check("ab|cd", "3x", "a|b");
    check("ab|cd", "X", "a|cd");
    check("ab|cd", "D", "a|b");
    check("ab|cd", "rx", "ab|xd");
    check("ab|cd", "2rx", "abx|x");
    check("ab|cd", "~", "abC|d");
    check("a|b\n  c", "J", "ab| c");
    check("one\nt|wo\nthree", ">>", "one\n\t|two\nthree");
    check("one\n    t|wo", "<lt><lt>", "one\n|two");
    check("one t|wo", "gUiw", "one |TWO");
}

#[test]
fn vim_yank_and_put_by_characters_and_lines() {
    check("|one two", "ywP", "one| one two");
    check("|one two", "yiw$p", "one twoon|e");
    check("o|ne\ntwo", "yyjp", "one\ntwo\n|one");
    check("o|ne\ntwo", "yyP", "|one\none\ntwo");
    check("o|ne\ntwo", "ddp", "two\n|one");
}

#[test]
fn vim_named_registers_and_the_clipboard() {
    let mut s = vim("o|ne two");
    press(&mut s, "\"ayiww\"byiw");
    press(&mut s, "$\"ap");
    assert_eq!(shown(&s), "one twoon|e");
    let answer = press(&mut s, "0\"+yiw");
    assert_eq!(answer["text"], "one", "the clipboard's text goes to the window");
    assert_eq!(s.clipboard, "one");
    s.clipboard = "pasted".into();
    press(&mut s, "\"+P");
    assert_eq!(shown(&s), "paste|done twoone");
}

#[test]
fn vim_visual_mode_selects_then_acts() {
    let mut s = vim("one |two three");
    press(&mut s, "ve");
    assert_eq!(s.selected_text(), "two");
    assert_eq!(s.keys.mode, crate::keymap::Mode::Visual);
    press(&mut s, "d");
    assert_eq!(shown(&s), "one | three");
    assert_eq!(s.keys.mode, crate::keymap::Mode::Normal);
    let mut s = vim("one\nt|wo\nthree");
    press(&mut s, "Vj");
    assert_eq!(s.selected_text(), "two\nthree");
    press(&mut s, "y");
    assert_eq!(shown(&s), "one\nt|wo\nthree", "the caret back where the selection began");
    press(&mut s, "ggP");
    assert_eq!(shown(&s), "|two\nthree\none\ntwo\nthree");
    let mut s = vim("a (b c|) d");
    press(&mut s, "vi(");
    assert_eq!(s.selected_text(), "b c");
    press(&mut s, "U");
    assert_eq!(shown(&s), "a (|B C) d");
    let mut s = vim("one |two");
    press(&mut s, "vlo");
    assert_eq!(s.tab.sel.focus, Pos::new(0, 4), "o: the other end moves");
    press(&mut s, "<Esc>");
    assert!(s.tab.sel.is_collapsed());
}

#[test]
fn vim_undo_redo_and_one_step_per_command() {
    let mut s = vim("|one two three");
    press(&mut s, "dwdw");
    assert_eq!(shown(&s), "|three");
    press(&mut s, "u");
    assert_eq!(s.tab.doc.plain_text(), "two three");
    press(&mut s, "u");
    assert_eq!(s.tab.doc.plain_text(), "one two three");
    press(&mut s, "<C-r>");
    assert_eq!(s.tab.doc.plain_text(), "two three");
    press(&mut s, "w");
    assert!(s.can_redo(), "a motion is no change: redo stays");
}

#[test]
fn vim_insert_mode_types_and_escape_steps_back() {
    let mut s = vim("a|c");
    press(&mut s, "ib");
    assert_eq!(s.keys.mode, crate::keymap::Mode::Insert);
    assert_eq!(shown(&s), "ab|c");
    press(&mut s, "<Esc>");
    assert_eq!(shown(&s), "a|bc");
    check("a|bc", "aX<Esc>", "ab|Xc");
    check("  a|bc", "IX<Esc>", "  |Xabc");
    check("a|bc", "AX<Esc>", "abc|X");
    check("  a|bc", "ox<Esc>", "  abc\n  |x");
    check("  a|bc", "Ox<Esc>", "  |x\n  abc");
    check("a|b", "3ix<Esc>", "axx|xb");
    check("|", "ione<CR>two<Esc>", "one\ntw|o");
}

#[test]
fn vim_waits_for_the_rest_of_a_command() {
    let mut s = vim("|one two");
    let answer = press(&mut s, "d2");
    assert_eq!(answer["pending"], "d2");
    assert_eq!(s.tab.doc.plain_text(), "one two");
    press(&mut s, "<Esc>");
    assert_eq!(s.keys.pending, vec![]);
    let answer = press(&mut s, "<Esc>");
    assert_eq!(answer["handled"], false, "nothing waits: Escape is the window's");
    press(&mut s, "Qzx");
    assert_eq!(shown(&s), "|ne two", "unknown keys are dropped, the next command works");
}

#[test]
fn vim_is_off_until_chosen_and_hostile_keys_change_nothing() {
    let mut s = session("text");
    assert!(s.run("keys.press", &json!({"keys": "dd"})).is_err());
    let mut s = vim("|text");
    assert!(s.run("keys.press", &json!({"keys": "<nope>"})).is_err());
    assert_eq!(s.tab.doc.plain_text(), "text");
    press(&mut s, "yy9999p");
    assert_eq!(s.tab.doc.blocks.len(), 10_000);
    assert!(s.run("keys.press", &json!({"keys": "yG9999p"})).is_err(), "a hundred million lines: refused before made");
    assert_eq!(s.tab.doc.blocks.len(), 10_000);
    assert_eq!(s.keys.mode, crate::keymap::Mode::Normal);
}

#[test]
fn vim_searches_forward_back_and_round_the_note() {
    check("|one cat\ntwo cat\nthree", "/cat<CR>", "one |cat\ntwo cat\nthree");
    check("|one cat\ntwo cat\nthree", "/cat<CR>n", "one cat\ntwo |cat\nthree");
    check("|one cat\ntwo cat\nthree", "/cat<CR>nn", "one |cat\ntwo cat\nthree");
    check("one cat\ntwo cat\nthr|ee", "?cat<CR>", "one cat\ntwo |cat\nthree");
    check("one cat\ntwo cat\nthr|ee", "?cat<CR>N", "one |cat\ntwo cat\nthree");
    check("|one cat\ntwo cat", "3/cat<CR>", "one |cat\ntwo cat");
    check("|f(x) f(y)", "/f(y<CR>", "f(x) |f(y)");
    check("c|at concat cat", "*", "cat concat |cat");
    check("cat concat c|at", "#", "|cat concat cat");
    check("|one two three", "d/thr<CR>", "|three");
    check("|a\nb", "/b<CR>/<CR>", "a\n|b");
    let mut s = vim("|text");
    assert!(s.run("keys.press", &json!({"keys": "/zzz<CR>"})).is_err(), "not found: said");
    assert!(s.run("keys.press", &json!({"keys": "/[<CR>"})).is_err(), "a bad pattern: said");
    assert_eq!(s.keys.mode, crate::keymap::Mode::Normal);
}

/// A search's matches are highlighted (Vim's `hlsearch`, on in Obsidian's Vim) until
/// `:nohlsearch`; `n` shows them again; none with Vim off.
#[test]
fn vim_highlights_a_searchs_matches_until_nohlsearch() {
    use crate::keymap::highlighted;
    let mut s = vim("|one cat\nconcat");
    assert!(highlighted(&s, "cat").is_empty(), "nothing searched yet");
    press(&mut s, "/cat<CR>");
    assert_eq!(highlighted(&s, "one cat"), vec![(4, 7)]);
    assert_eq!(highlighted(&s, "concat cat"), vec![(3, 6), (7, 10)]);
    press(&mut s, ":noh<CR>");
    assert!(highlighted(&s, "one cat").is_empty(), ":noh hides them");
    press(&mut s, "n");
    assert_eq!(highlighted(&s, "one cat"), vec![(4, 7)], "n shows them again");
    press(&mut s, "*");
    assert_eq!(highlighted(&s, "concat cat"), vec![(0, 6)], "* highlights its word");
    press(&mut s, "/x*<CR>");
    assert!(highlighted(&s, "abc").is_empty(), "empty matches aren't highlighted");
    press(&mut s, "/o<CR>");
    s.run("editor.setKeymap", &json!({"keymap": "default"})).unwrap();
    assert!(highlighted(&s, "one").is_empty(), "Vim off: none");
}

/// `:map` and its kin: keys standing for others, mapped again or not, with a count and `.`;
/// keys that begin a longer mapping wait; `<Leader>`; a mapping that never ends is stopped.
#[test]
fn vim_maps_keys_to_others() {
    check("|one\ntwo\nthree", ":nnoremap x dd<CR>x", "|two\nthree");
    check("|one\ntwo\nthree", ":nnoremap x dd<CR>2x", "|three");
    check("|one\ntwo\nthree", ":nnoremap x dd<CR>x.", "|three");
    check("|abc", ":nmap a x<CR>:nmap b a<CR>b", "|bc");
    check("|abc", ":nmap a x<CR>:nnoremap b a<CR>bZ<Esc>", "a|Zbc");
    check("|one\ntwo", ":nmap gq dd<CR>gq", "|two");
    check("|one", ":nmap ab dd<CR>ax<Esc>", "o|xne");
    check("|one\ntwo", ":let mapleader = \",\"<CR>:nmap <lt>Leader>d dd<CR>,d", "|two");
    check("|one", ":imap jk <lt>Esc><CR>ixjk", "|xone");
    check("|one", ":vmap q d<CR>vlq", "|e");
    check("|one", ":nmap d x<CR>vld", "|e");
    let mut s = vim("|abc");
    press(&mut s, ":nmap a a<CR>");
    assert!(s.run("keys.press", &json!({"keys": "a"})).is_err(), "a mapping without end is stopped");
    assert!(s.run("keys.press", &json!({"keys": ":nmap <lt>expr> a b<CR>"})).is_err());
    press(&mut s, ":nunmap a<CR>");
    press(&mut s, "x");
    assert_eq!(shown(&s), "|bc");
}

/// The vault's `.obsidian.vimrc` (Obsidian's Vim users keep their mappings there): its
/// mappings are read when Vim first takes keys; its other lines are left.
#[test]
fn vim_reads_the_mappings_of_the_vaults_vimrc() {
    let (dir, mut s) = temp_vault("vimrc");
    std::fs::write(
        dir.join(".obsidian.vimrc"),
        "\" mine\nset clipboard=unnamed\nlet mapleader=\" \"\nnnoremap <Space>x dd\nexmap back obcommand app:go-back\n",
    )
    .unwrap();
    std::fs::write(dir.join("notes/A.md"), "one\ntwo").unwrap();
    s.run("file.open", &json!({"path": "notes/A.md"})).unwrap();
    s.run("editor.setKeymap", &json!({"keymap": "vim"})).unwrap();
    s.run("select.set", &json!({"anchor": {"block": 0, "off": 0}})).unwrap();
    press(&mut s, " x");
    assert_eq!(s.tab.doc.plain_text(), "two");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn vim_shows_the_line_being_typed() {
    let mut s = vim("|one");
    let answer = press(&mut s, "/on");
    assert_eq!(answer["prompt"], "/on");
    press(&mut s, "<BS><BS><BS>");
    assert_eq!(press(&mut s, "")["prompt"], serde_json::Value::Null, "Backspace on an empty line closes it");
    press(&mut s, ":abc<Esc>");
    assert_eq!(press(&mut s, "")["prompt"], serde_json::Value::Null);
    assert_eq!(s.tab.doc.plain_text(), "one");
}

#[test]
fn vim_command_line_goes_to_lines_and_substitutes() {
    check("|a\nb\nc", ":3<CR>", "a\nb\n|c");
    check("|a b a\na", ":s/a/x/<CR>", "|x b a\na");
    check("|a b a\na", ":s/a/x/g<CR>", "|x b x\na");
    check("|a b a\na", ":%s/a/x/g<CR>", "x b x\n|x");
    check("|a b\nc d", ":%s/\\(\\w\\) \\(\\w\\)/\\2 \\1<CR>", "b a\n|d c");
    check("|key=val", ":s/=/ & /<CR>", "|key = val");
    check("|one two", ":s/ /\\r/<CR>", "|one\ntwo");
    check("a\n|b\nc\nd", ":.,+1d<CR>", "a\n|d");
    check("a\nb\nc\n|d", "kVk:s/^/- /<CR>", "a\n- b\n|- c\nd");
    let mut s = vim("|a");
    assert!(s.run("keys.press", &json!({"keys": ":frobnicate<CR>"})).is_err());
    assert!(s.run("keys.press", &json!({"keys": ":s/zzz/y/<CR>"})).is_err());
    press(&mut s, ":s/a/b/<CR>");
    press(&mut s, "u");
    assert_eq!(s.tab.doc.plain_text(), "a", "one step of undo");
}

#[test]
fn vim_marks_and_jumps() {
    check("o|ne\ntwo\nthree", "majj'a", "|one\ntwo\nthree");
    check("o|ne\ntwo\nthree", "majj`a", "o|ne\ntwo\nthree");
    check("o|ne\ntwo\nthree", "majjd'a", "|");
    check("o|ne\ntwo\nthree", "G''", "|one\ntwo\nthree");
    check("o|ne\ntwo\nthree", "G``", "o|ne\ntwo\nthree");
    let mut s = vim("|text");
    assert!(s.run("keys.press", &json!({"keys": "'z"})).is_err(), "a mark never set");
}

#[test]
fn vim_records_and_plays_macros() {
    let mut s = vim("|a\nb\nc\nd");
    let answer = press(&mut s, "qqA!<Esc>j");
    assert_eq!(answer["recording"], "q");
    press(&mut s, "q");
    assert_eq!(press(&mut s, "")["recording"], serde_json::Value::Null);
    press(&mut s, "@q");
    press(&mut s, "@@");
    assert_eq!(s.tab.doc.plain_text(), "a!\nb!\nc!\nd");
    press(&mut s, "u");
    assert_eq!(s.tab.doc.plain_text(), "a!\nb!\nc\nd");
    let mut s = vim("|x");
    press(&mut s, ":s/x/xx/<CR>2@:");
    assert_eq!(s.tab.doc.plain_text(), "xxxx", "@: the command line again");
    let mut s = vim("|x");
    press(&mut s, "qa@aq");
    assert!(s.run("keys.press", &json!({"keys": "@a"})).is_err(), "a macro calling itself stops");
    let mut s = vim("|x");
    press(&mut s, "qbylpq");
    assert!(s.run("keys.press", &json!({"keys": "9999@b"})).is_ok());
    assert!(s.run("keys.press", &json!({"keys": "qcqqc9999@bq9999@c"})).is_err(), "the key budget holds");
}

#[test]
fn vim_scrolls_half_the_view_and_reselects() {
    let text = (0..40).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    let mut s = vim(&format!("|{text}"));
    s.keys.view_rows = 10;
    press(&mut s, "<C-d>");
    assert_eq!(s.tab.sel.focus.block, 5);
    press(&mut s, "<C-u>");
    assert_eq!(s.tab.sel.focus.block, 0);
    press(&mut s, "vjj<Esc>gv");
    assert_eq!(s.keys.mode, crate::keymap::Mode::Visual);
    assert_eq!(s.selected_text(), "line 0\nline 1\nl");
}

#[test]
fn vim_jumps_back_and_forth() {
    let text = (0..30).map(|i| format!("l{i}")).collect::<Vec<_>>().join("\n");
    let mut s = vim(&format!("|{text}"));
    press(&mut s, "10G20G");
    assert_eq!(s.tab.sel.focus.block, 19);
    press(&mut s, "<C-o>");
    assert_eq!(s.tab.sel.focus.block, 9);
    press(&mut s, "<C-o>");
    assert_eq!(s.tab.sel.focus.block, 0);
    press(&mut s, "<C-i>");
    assert_eq!(s.tab.sel.focus.block, 9);
    press(&mut s, "<Tab>");
    assert_eq!(s.tab.sel.focus.block, 19, "Tab is <C-i>");
    press(&mut s, "jj");
    assert_eq!(s.tab.sel.focus.block, 21, "j is no jump");
    press(&mut s, "<C-o>");
    assert_eq!(s.tab.sel.focus.block, 9);
}

#[test]
fn vim_screen_lines_and_rows_come_from_the_window() {
    let text = (0..30).map(|i| format!("  l{i}")).collect::<Vec<_>>().join("\n");
    let mut s = vim(&format!("|{text}"));
    assert!(s.run("keys.press", &json!({"keys": "H"})).is_err(), "no window: no screen lines");
    s.keys.screen.lines = Some((5, 15));
    press(&mut s, "L");
    assert_eq!(s.tab.sel.focus, Pos::new(15, 2));
    press(&mut s, "H");
    assert_eq!(s.tab.sel.focus, Pos::new(5, 2));
    press(&mut s, "M");
    assert_eq!(s.tab.sel.focus.block, 10);
    press(&mut s, "3H");
    assert_eq!(s.tab.sel.focus.block, 7);
    // A long line wrapped in two rows: gj goes to the second, on the same line.
    s.keys.screen = crate::keymap::Screen {
        lines: Some((5, 15)),
        from: Pos::new(7, 2),
        row_down: Some(Pos::new(7, 3)),
        row_up: Some(Pos::new(6, 2)),
    };
    press(&mut s, "gj");
    assert_eq!(s.tab.sel.focus, Pos::new(7, 3));
    press(&mut s, "gj");
    assert_eq!(s.tab.sel.focus.block, 8, "the caret moved since: the note's lines");
    press(&mut s, "dd");
    assert_eq!(s.tab.doc.blocks.len(), 29);
}

#[test]
fn vim_replace_mode_types_over() {
    check("a|bcd", "RXY<Esc>", "aX|Yd");
    check("a|b", "RXYZ<Esc>", "aXY|Z");
    check("a|bcd", "RXY<BS><BS>Z<Esc>", "a|Zcd");
    check("a|bc", "2RX<Esc>", "aX|X");
    let mut s = vim("a|bcd");
    let answer = press(&mut s, "RX");
    assert_eq!(answer["mode"], "replace");
    press(&mut s, "<Esc>l.");
    assert_eq!(s.tab.doc.plain_text(), "aXXd", "`.` types over again");
    press(&mut s, "uu");
    assert_eq!(s.tab.doc.plain_text(), "abcd");
}

#[test]
fn vim_visual_block_takes_columns() {
    let mut s = vim("a|bcd\nefgh\nijkl");
    press(&mut s, "<C-v>jl");
    assert_eq!(s.keys.mode, crate::keymap::Mode::VisualBlock);
    assert_eq!(s.selected_text(), "fg", "the caret's line");
    assert_eq!(s.tab.others.len(), 1, "the other line shows as another cursor");
    press(&mut s, "d");
    assert_eq!(shown(&s), "a|d\neh\nijkl");
    assert!(s.tab.others.is_empty(), "the block's cursors go with it");
    press(&mut s, "jjp");
    assert_eq!(s.tab.doc.plain_text(), "ad\neh\nijbckl\n  fg", "put back as a block, after the caret's column");
    check("a|bcd\nefgh\nijkl", "<C-q>jjIX<Esc>", "a|Xbcd\neXfgh\niXjkl");
    check("a|bcd\nefgh\nijkl", "<C-v>jjlAX<Esc>", "abc|Xd\nefgXh\nijkXl");
    check("a|bcd\nef\nijkl", "<C-v>jj$AX<Esc>", "abcd|X\nefX\nijklX");
    check("a|bcd\nefgh", "<C-v>jlcZ<Esc>", "a|Zd\neZh");
    check("a|bcd\nefgh", "<C-v>jlrx", "a|xxd\nexxh");
    check("a|bcd\nefgh", "<C-v>jlU", "a|BCd\neFGh");
    check("a|bcd\nefgh", "<C-v>jly$p", "abcd|bc\nefghfg");
}
