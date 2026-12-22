//! Typing, Enter, Tab and the like against what Obsidian 1.15.1 was observed to do with the same
//! keys on the same text (2026-12-22, black box; the method: `docs/obsidian-inventory.md`).
//! `|` is the caret, `<` and `>` the ends of the selection. A key is pressed by its shortcut's
//! name, `t:` types letters one by one as in the window, `cmd:` runs a command.

use super::*;
use crate::Selection;
use pyrite_model::Pos;

type Case = (&'static str, &'static [&'static str], &'static str);

/// What both do.
#[rustfmt::skip]
const AS_OBSIDIAN: &[Case] = &[
    ("- one|", &["Enter"], "- one\n- |"),
    ("- on|e two", &["Enter"], "- on\n- |e two"),
    ("1. one|\n2. two", &["Enter"], "1. one\n2. |\n3. two"),
    ("9. one|", &["Enter"], "9. one\n10. |"),
    ("1) one|", &["Enter"], "1) one\n2) |"),
    ("- [x] one|", &["Enter"], "- [x] one\n- [ ] |"),
    ("> one|", &["Enter"], "> one\n> |"),
    ("> one\n> |", &["Enter"], "> one\n\n|"),
    ("> [!note] T|", &["Enter"], "> [!note] T\n> |"),
    ("- a\n\t- b|", &["Enter"], "- a\n\t- b\n\t- |"),
    ("* one|", &["Enter"], "* one\n* |"),
    ("|- one", &["Enter"], "\n|- one"),
    ("- |one", &["Enter"], "- \n- |one"),
    ("- one\n- |", &["Enter"], "- one\n|"),
    ("- one\n\t- |", &["Enter"], "- one\n- |"),
    ("1. one\n2. |\n3. three", &["Enter"], "1. one\n|\n2. three"),
    ("- [ ] a\n- [ ] |", &["Enter"], "- [ ] a\n|"),
    ("- [/] one|", &["Enter"], "- [/] one\n- [ ] |"),
    ("# T|", &["Enter"], "# T\n|"),
    ("> - a|", &["Enter"], "> - a\n> - |"),
    ("- one|", &["Shift+Enter"], "- one\n  |"),
    ("- |one", &["Backspace"], "-|one"),
    ("- a\n\t- |", &["Backspace"], "- a\n\t-|"),
    ("- a\n- b|\n- c", &["Tab"], "- a\n\t- b|\n- c"),
    ("- a|", &["Tab"], "- a|"),
    ("- a\n- b|\n\t- c", &["Tab"], "- a\n\t- b|\n\t\t- c"),
    ("1. a\n2. b|\n3. c", &["Tab"], "1. a\n\t1. b|\n2. c"),
    ("1. a\n\t1. b|\n2. c", &["Shift+Tab"], "1. a\n2. b|\n3. c"),
    ("- a\n\t- b|\n\t\t- c", &["Shift+Tab"], "- a\n- b|\n\t- c"),
    ("ab|cd", &["Tab"], "\tab|cd"),
    ("\tab|cd", &["Shift+Tab"], "ab|cd"),
    ("    ab|cd", &["Shift+Tab"], "ab|cd"),
    ("<- a\n- b\n>- c", &["Tab"], "<- a\n- b\n>- c"),
    ("# a|", &["Tab"], "\t# a|"),
    ("> a|", &["Tab"], "> \ta|"),
    ("one\ntw|o\nthree", &["cmd:edit.deleteLine"], "one\nth|ree"),
    ("one\ntw|o", &["cmd:edit.deleteLine"], "one|"),
    ("1. a\n2. b|\n3. c", &["cmd:edit.deleteLine"], "1. a\n2. c|"),
    ("one\nlonger li|ne\nab\nx", &["cmd:edit.deleteLine"], "one\nab|\nx"),
    ("o<ne\ntw>o\nthree", &["cmd:edit.deleteLine"], "th|ree"),
    ("a|", &["t:("], "a(|)"),
    ("|a", &["t:("], "(|a"),
    ("x| a", &["t:("], "x(|) a"),
    ("|", &["t:["], "[|]"),
    ("|", &["t:[["], "[[|]]"),
    ("|", &["t:{"], "{|}"),
    ("|", &["t:\""], "\"|\""),
    ("a|", &["t:\""], "a\"|"),
    ("a|", &["t:'"], "a'|"),
    ("|", &["t:()"], "()|"),
    ("|", &["t:(a)"], "(a)|"),
    ("|", &["t:\"a\""], "\"a\"|"),
    ("|", &["t:(", "Backspace"], "|"),
    ("|", &["t:[[", "Backspace"], "[|]"),
    ("<abc>", &["t:("], "(<abc>)"),
    ("<abc>", &["t:["], "[<abc>]"),
    ("<abc>", &["t:[["], "[[<abc>]]"),
    ("<abc>", &["t:\""], "\"<abc>\""),
    ("<abc>", &["t:'"], "'<abc>'"),
    ("<abc>", &["t:*"], "*<abc>*"),
    ("<abc>", &["t:**"], "**<abc>**"),
    ("<abc>", &["t:_"], "_<abc>_"),
    ("<abc>", &["t:`"], "`<abc>`"),
    ("<abc>", &["t:~"], "~<abc>~"),
    ("<abc>", &["t:~~"], "~~<abc>~~"),
    ("<abc>", &["t:="], "=<abc>="),
    ("<abc>", &["t:=="], "==<abc>=="),
    ("<abc>", &["t:$"], "$<abc>$"),
    ("<abc>", &["t:%"], "%<abc>%"),
    ("x |", &["t:**b**"], "x **b**|"),
    ("x |", &["t:*b*"], "x *b*|"),
    ("x |", &["t:__"], "x __|"),
    ("a|", &["t:_"], "a_|"),
    ("a|", &["t:*"], "a*|"),
    ("x |", &["t:`"], "x `|`"),
    ("x |", &["t:`b`"], "x `b`|"),
    ("|", &["t:```"], "```|\n```"),
    ("|", &["t:```js", "Enter"], "```js\n|\n```"),
    ("x |", &["t:="], "x =|"),
    ("x |", &["t:=="], "x ==|"),
    ("x |", &["t:==b=="], "x ==b==|"),
    ("x |", &["t:~~"], "x ~~|"),
    ("x |", &["t:$"], "x $|"),
    ("x |", &["t:$$"], "x $$|"),
    ("x |", &["t:`", "Backspace"], "x |"),
    ("```\n|\n```", &["t:(*"], "```\n(*|)\n```"),
    ("|", &["t:- [ ] a"], "- [ ] a|"),
    ("- |", &["t:[ "], "- [ |]"),
    ("|", &["cmd:format.insertMath"], "$$\n|\n$$"),
    ("ab|cd", &["cmd:format.insertMath"], "$$\nab|cd\n$$"),
    ("<ab>", &["cmd:format.insertMath"], "$$\n<ab>\n$$"),
    ("ab|cd", &["cmd:format.insertRule"], "ab\n\n---\n|cd"),
    ("ab|", &["cmd:format.insertRule"], "ab\n\n---\n|"),
    ("|", &["cmd:format.codeBlock"], "```\n|\n```"),
    ("<ab>", &["cmd:format.codeBlock"], "```\n<ab>\n```"),
    ("ab|cd", &["cmd:format.codeBlock"], "```\nab|cd\n```"),
    ("ab|cd", &["Shift+Enter"], "ab\n|cd"),
    ("1. one|", &["Shift+Enter"], "1. one\n   |"),
    ("- a\n\t- b|", &["Shift+Enter"], "- a\n\t- b\n\t  |"),
    ("- [ ] a|", &["Shift+Enter"], "- [ ] a\n      |"),
    ("> a|", &["Shift+Enter"], "> a\n> |"),
    ("# a|", &["Shift+Enter"], "# a\n|"),
    ("- a|b", &["Shift+Enter"], "- a\n  |b"),
    ("```\na|\n```", &["Shift+Enter"], "```\na\n|\n```"),
    ("- a|", &["Shift+Enter", "t:b", "Shift+Enter", "t:c"], "- a\n  b\n  c|"),
    ("10. one|", &["Shift+Enter"], "10. one\n    |"),
    ("- a|", &["Shift+Enter", "t:b", "Enter"], "- a\n  b\n- |"),
    ("- a\n\t- b|", &["Tab"], "- a\n\t- b|"),
    ("- a\n\t- b\n\t- c|", &["Tab"], "- a\n\t- b\n\t\t- c|"),
    ("- a\n\t- b\n- c|", &["Tab"], "- a\n\t- b\n\t- c|"),
    ("- a\n\n- b|", &["Tab"], "- a\n\n\t- b|"),
    ("text\n- a|", &["Tab"], "text\n- a|"),
    ("- a\n- b\n- c|", &["Tab", "Tab"], "- a\n- b\n\t- c|"),
    ("- a|\n- b", &["Tab"], "- a|\n- b"),
    ("- [ ] a|", &["Tab"], "- [ ] a|"),
    ("1. a|", &["Tab"], "1. a|"),
    ("- a\n- |", &["Tab"], "- a\n\t- |"),
    ("- |", &["Tab"], "- |"),
    ("- a\n<- b\n- c>", &["Tab"], "- a\n\t<- b\n\t- c>"),
    ("<- a\n- b>", &["Tab"], "<- a\n- b>"),
    ("- a\n<- b\n\t- c>\n- d", &["Tab"], "- a\n\t<- b\n\t\t- c>\n- d"),
    ("> - a\n> - b|", &["Tab"], "> - a\n> \t- b|"),
    ("> ab|cd", &["Tab"], "> \tab|cd"),
    ("```\nab|cd\n```", &["Tab"], "```\n\tab|cd\n```"),
    ("1. a\n2. b|\n\t1. c\n3. d", &["Tab"], "1. a\n\t1. b|\n\t\t1. c\n2. d"),
    ("1. a\n\t1. b|\n\t\t1. c\n\t2. d\n2. e", &["Shift+Tab"], "1. a\n2. b|\n\t1. c\n\t2. d\n3. e"),
    ("- a|\n\t- b", &["Shift+Tab"], "- a|\n\t- b"),
    ("- a\n\t- b|\n\t- c", &["Shift+Tab"], "- a\n- b|\n\t- c"),
    ("|abc", &["Tab"], "\t|abc"),
    ("|", &["Tab"], "\t|"),
    ("- a\n- b|\n  more\n- c", &["Tab"], "- a\n\t- b|\n\t  more\n- c"),
    ("> \ta|", &["Shift+Tab"], "> a|"),
    ("1. a\n\t1. |", &["Enter"], "1. a\n2. |"),
    ("- [ ] a\n\t- [ ] |", &["Enter"], "- [ ] a\n- [ ] |"),
    ("- a\n\t- |", &["Enter", "Enter"], "- a\n|"),
    ("- a\n\t- b\n\t\t- |", &["Enter"], "- a\n\t- b\n\t- |"),
    ("> - a\n> - |", &["Enter"], "> - a\n> |"),
    ("> one\n> |\n> two", &["Enter"], "> one\n\n|\n> two"),
    ("> |", &["Enter"], "\n|"),
    ("> 1. a|", &["Enter"], "> 1. a\n> 2. |"),
    ("> - [x] a|", &["Enter"], "> - [x] a\n> - [ ] |"),
    ("> > a|", &["Enter"], "> > a\n> > |"),
    ("> > a\n> > |", &["Enter"], "> > a\n> \n> |"),
    ("- a\n- |\n- b", &["Enter"], "- a\n|\n- b"),
    ("1. a\n2. |\n3. b\n4. c", &["Enter"], "1. a\n|\n2. b\n3. c"),
    ("1. a|\n1. b\n1. c", &["Enter"], "1. a\n2. |\n3. b\n4. c"),
    ("1. a|\n5. b\n9. c", &["Enter"], "1. a\n2. |\n3. b\n4. c"),
    ("1. a|\n\t1. x\n2. b", &["Enter"], "1. a\n\t1. |\n\t2. x\n2. b"),
    ("1. a|\n2. b\n3. c\n4. d", &["Delete"], "1. a|2. b\n2. c\n3. d"),
    ("1. a\n2. |b\n3. c", &["Backspace", "Backspace", "Backspace", "Backspace"], "1. a|b\n2. c"),
    ("1. a\n<2. b\n>3. c\n4. d", &["Backspace"], "1. a\n|2. c\n3. d"),
    ("abcdef\nxy|", &["cmd:edit.deleteLine"], "abcdef|"),
    ("ab|c", &["cmd:edit.deleteLine"], "|"),
    ("- |", &["t:```"], "- ```|\n  ```"),
    ("|", &["t:~~~"], "~~~|"),
    ("<abc>", &["t:#"], "#|"),
    ("<abc>", &["t:-"], "-|"),
    ("<abc>", &["t:<"], "<|"),
    ("<abc>", &["t:/"], "/|"),
    ("<abc>", &["t:|"], "||"),
    ("<ab\ncd>", &["cmd:format.insertMath"], "$$\n<ab\ncd>\n$$"),
    ("ab|", &["cmd:format.insertMath"], "$$\nab|\n$$"),
    ("- a|\n\t- x\n- b", &["Enter"], "- a\n\t- |\n\t- x\n- b"),
    ("- a|b\n\t- x\n- c", &["Enter"], "- a\n- |b\n\t- x\n- c"),
    ("1. a|\n\t- x\n2. b", &["Enter"], "1. a\n\t- |\n\t- x\n2. b"),
    ("- [ ] a|\n\t- [ ] x", &["Enter"], "- [ ] a\n\t- [ ] |\n\t- [ ] x"),
    ("- |a\n\t- x", &["Enter"], "- \n- |a\n\t- x"),
    ("- a|\n\t1. x\n\t2. y", &["Enter"], "- a\n\t1. |\n\t2. x\n\t3. y"),
    ("- a|\n  more\n- b", &["Enter"], "- a\n- |\n  more\n- b"),
    ("- a\n  more|\n- b", &["Enter"], "- a\n  more\n- |\n- b"),
    ("- a\n  |\n- b", &["Enter"], "- a\n|\n- b"),
    ("1. a\n   more|\n2. b", &["Enter"], "1. a\n   more\n2. |\n3. b"),
    ("- a\n\t- b\n\t  more|", &["Enter"], "- a\n\t- b\n\t  more\n\t- |"),
    ("\tab|", &["Enter"], "\tab\n\t|"),
    ("   ab|", &["Enter"], "   ab\n   |"),
    ("```\n\tab|\n```", &["Enter"], "```\n\tab\n\t|\n```"),
    ("- a|\n\n- b", &["Enter"], "- a\n- |\n\n- b"),
    ("- a\n\n- |", &["Enter"], "- a\n\n|"),
    ("- a\n- |\n\t- x", &["Enter"], "- a\n|\n\t- x"),
    ("- a\n\t- |\n\t\t- x\n\t- y", &["Enter"], "- a\n- |\n\t\t- x\n\t- y"),
    ("- a|\n\n\t- x", &["Enter"], "- a\n\t- |\n\n\t- x"),
    ("- a\n    - x\n- b|", &["Tab"], "- a\n    - x\n\t- b|"),
    ("- a\n* b|", &["Tab"], "- a\n\t* b|"),
    ("- a\n1. b|", &["Tab"], "- a\n\t1. b|"),
    ("- a\n  mo|re", &["Tab"], "- a\n\t  mo|re"),
    ("- a\n- b\n\t- c|\n\t- d", &["Tab"], "- a\n- b\n\t- c|\n\t- d"),
    ("- a\n\t- b\n\t  mo|re", &["Shift+Tab"], "- a\n\t- b\n  mo|re"),
    ("```\n- a|\n```", &["Tab"], "```\n\t- a|\n```"),
    ("a<bc>d", &["Shift+Enter"], "a\n|d"),
    ("> - a|", &["Shift+Enter"], "> - a\n>   |"),
    ("> a\n> |b", &["Enter"], "> a\n> \n> |b"),
    ("|> a", &["Enter"], "\n|> a"),
    ("> |a", &["Enter"], "> \n> |a"),
    ("> ```\n> a|", &["Enter"], "> ```\n> a\n> |"),
    ("a\n<b\nc>", &["Tab"], "a\n\t<b\n\tc>"),
    ("```\n<ab>\n```", &["t:("], "```\n(<ab>)\n```"),
    ("it <is> ok", &["t:'"], "it '<is>' ok"),
];

/// Where Pyrite does otherwise, on purpose.
#[rustfmt::skip]
const PYRITES_OWN: &[Case] = &[
    // A blank line gets no indent: it would only be trailing white space.
    ("<a\n\nb>", &["Tab"], "\t<a\n\n\tb>"),
    // An apostrophe in most languages.
    ("|", &["t:'"], "'|"),
    // One star may be a bullet or a product; Obsidian closes it.
    ("x |", &["t:*"], "x *|"),
    // The closing stars are written; Obsidian writes none.
    ("x |", &["t:**"], "x **|**"),
    // The caret stays in the text; Obsidian selects the type to change it.
    ("ab|cd", &["cmd:format.insertCallout"], "> [!note]\n> ab|cd"),
    // The numbers after a bullet stay; Obsidian starts again at 1.
    ("1. a\n\t- |\n2. b", &["Enter"], "1. a\n- |\n2. b"),
    // Typing a letter changes no other line; Obsidian counts the whole list again.
    ("1. a|\n5. b\n9. c", &["t:x"], "1. ax|\n5. b\n9. c"),
    // No code block starts in a line's middle.
    ("ab |", &["t:```"], "ab ```|"),
    // The fence closes the block; Obsidian opens another.
    ("```\nabc\n|", &["t:```"], "```\nabc\n```|"),
    // The list goes on counting over an item's own.
    ("1. a|b\n\t1. x\n2. c", &["Enter"], "1. a\n2. |b\n\t1. x\n3. c"),
    // An item's own goes with it, whatever its indent is written with.
    ("- a\n- b|\n  - c", &["Tab"], "- a\n\t- b|\n\t  - c"),
];

/// The text with its caret or selection drawn in it, read into a session.
fn drawn(text: &str) -> Session {
    let (a, b, text) = if let (Some(a), false) = (text.find('<'), text.contains('|')) {
        let text = text.replacen('<', "", 1);
        let b = text.rfind('>').unwrap();
        (a, b, format!("{}{}", &text[..b], &text[b + 1..]))
    } else {
        let a = text.find('|').unwrap();
        (a, a, text.replacen('|', "", 1))
    };
    let pos = |i: usize| {
        let before = &text[..i];
        Pos::new(before.matches('\n').count(), i - before.rfind('\n').map_or(0, |x| x + 1))
    };
    let mut s = Session::new(Document::from_text(&text).unwrap());
    s.tab.sel = Selection { anchor: pos(a), focus: pos(b) };
    s
}

fn draw(s: &Session) -> String {
    let mut lines: Vec<String> = s.tab.doc.blocks.iter().map(|b| b.text.clone()).collect();
    let (a, b) = s.tab.sel.ordered();
    if a == b {
        lines[b.block].insert(b.off, '|');
    } else {
        lines[b.block].insert(b.off, '>');
        lines[a.block].insert(a.off, '<');
    }
    lines.join("\n")
}

fn wrong(cases: &[Case]) -> Vec<String> {
    let mut wrong = Vec::new();
    for (text, acts, expected) in cases {
        let mut s = drawn(text);
        let kinds = |s: &Session| s.tab.doc.blocks.iter().map(|b| b.kind).collect::<Vec<_>>();
        for act in *acts {
            if let Some(letters) = act.strip_prefix("t:") {
                for c in letters.chars() {
                    s.run("text.insert", &json!({"text": c.to_string(), "autoPair": true})).unwrap();
                }
            } else {
                let id = act.strip_prefix("cmd:").or_else(|| s.by_shortcut(act).map(|c| c.id)).unwrap();
                s.run(id, &json!({})).unwrap();
            }
            // The lines' kinds, worked out for the lines changed only, are those of the whole.
            let kept = kinds(&s);
            s.tab.doc.reclassify();
            assert_eq!(kept, kinds(&s), "{text:?} {acts:?}");
        }
        let found = draw(&s);
        if found != *expected {
            wrong.push(format!("{text:?} {acts:?}: {found:?}, not {expected:?}"));
        }
    }
    wrong
}

#[test]
fn the_keyboard_edits_as_observed_in_obsidian() {
    let wrong = wrong(AS_OBSIDIAN);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn where_the_keyboard_edits_otherwise_is_on_purpose() {
    let wrong = wrong(PYRITES_OWN);
    assert!(wrong.is_empty(), "{wrong:#?}");
}
