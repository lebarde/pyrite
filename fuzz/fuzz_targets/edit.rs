//! Editing: a note's text, then commands chosen by the input, as the keyboard and agents run
//! them. No command panics (libFuzzer's hook aborts before `Session::run` could catch it), the
//! note always reads back as it is written, and undoing everything gives back the text.
#![no_main]
use libfuzzer_sys::fuzz_target;
use pyrite_engine::Session;
use pyrite_model::Document;
use serde_json::{Value, json};

/// Commands that edit or move within the note, and need neither files nor a window.
const COMMANDS: &[&str] = &[
    "text.insert",
    "text.enter",
    "text.lineBreak",
    "text.backspace",
    "text.delete",
    "text.deleteWordBackward",
    "text.deleteWordForward",
    "edit.paste",
    "edit.pastePlain",
    "edit.cut",
    "edit.indent",
    "edit.unindent",
    "edit.deleteLine",
    "edit.moveLineUp",
    "edit.moveLineDown",
    "edit.moveSelection",
    "edit.undo",
    "edit.redo",
    "edit.repeat",
    "format.bold",
    "format.italic",
    "format.strikethrough",
    "format.highlight",
    "format.code",
    "format.inlineMath",
    "format.heading",
    "format.blockquote",
    "format.codeBlock",
    "format.bulletList",
    "format.numberedList",
    "format.taskList",
    "format.toggleTask",
    "format.cycleList",
    "format.toggleFold",
    "format.foldAll",
    "format.unfoldAll",
    "format.toggleComment",
    "format.clear",
    "caret.left",
    "caret.right",
    "caret.up",
    "caret.down",
    "caret.wordLeft",
    "caret.wordRight",
    "caret.paragraphUp",
    "caret.paragraphDown",
    "caret.lineStart",
    "caret.lineEnd",
    "caret.docStart",
    "caret.docEnd",
    "select.all",
    "select.set",
    "select.addCursor",
    "select.addCursorAbove",
    "select.addCursorBelow",
    "select.addNextOccurrence",
    "select.clearCursors",
    "table.nextCell",
    "table.prevCell",
    "table.nextRow",
    "table.deleteBackward",
    "table.deleteForward",
    "table.insertRowBelow",
    "table.insertRowAbove",
    "table.deleteRow",
    "table.insertColumnRight",
    "table.insertColumnLeft",
    "table.deleteColumn",
    "table.duplicateRow",
    "table.duplicateColumn",
    "table.moveRowUp",
    "table.moveRowDown",
    "table.moveColumnLeft",
    "table.moveColumnRight",
    "table.alignColumn",
    "table.addRow",
    "table.addColumn",
    "table.delete",
    "table.insert",
];

/// Reads the input as choices.
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn byte(&mut self) -> u8 {
        let (b, rest) = self.0.split_first().map_or((0, &[][..]), |(b, r)| (*b, r));
        self.0 = rest;
        b
    }
    fn number(&mut self) -> u64 {
        match self.byte() {
            250 => u64::MAX,
            251 => u32::MAX as u64,
            n => (n % 24) as u64,
        }
    }
    fn text(&mut self) -> String {
        let n = (self.byte() % 12) as usize;
        let (t, rest) = self.0.split_at(n.min(self.0.len()));
        self.0 = rest;
        String::from_utf8_lossy(t).into_owned()
    }
    fn pos(&mut self) -> Value {
        json!({"block": self.number(), "off": self.number()})
    }
}

fn params(id: &str, b: &mut Bytes) -> Value {
    match id {
        "text.insert" | "edit.paste" | "edit.pastePlain" => json!({"text": b.text()}),
        "select.set" => json!({"anchor": b.pos(), "focus": b.pos()}),
        "select.addCursor" => json!({"at": b.pos()}),
        "edit.moveSelection" => json!({"to": b.pos(), "copy": b.byte() % 2 == 0}),
        "format.heading" => json!({"level": b.number()}),
        "table.insert" => json!({"rows": b.number(), "columns": b.number()}),
        "table.alignColumn" => {
            let align = ["left", "center", "right", "none"].get((b.byte() % 4) as usize).copied();
            json!({ "align": align })
        }
        "format.toggleTask" | "format.toggleFold" => json!({"block": b.number()}),
        _ => json!({}),
    }
}

fn written(s: &Session) -> Vec<u8> {
    pyrite_formats::write(pyrite_formats::Format::Markdown, &s.tab.doc).expect("writes")
}

fuzz_target!(|data: &[u8]| {
    let split = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    let (text, rest) = data.split_at(split);
    let Ok(text) = std::str::from_utf8(text) else { return };
    let Ok(doc) = Document::from_text(text) else { return };
    let mut s = Session::new(doc);
    let start = written(&s);
    let mut b = Bytes(rest.get(1..).unwrap_or(&[]));
    for _ in 0..40 {
        if b.0.is_empty() {
            break;
        }
        let id = COMMANDS[b.byte() as usize % COMMANDS.len()];
        let p = params(id, &mut b);
        let _ = s.run(id, &p);
        // What Pyrite would save reads back as the same note.
        let now = written(&s);
        let again = pyrite_formats::read(pyrite_formats::Format::Markdown, &now).expect("reads");
        assert_eq!(pyrite_formats::write(pyrite_formats::Format::Markdown, &again).expect("writes"), now);
    }
    for _ in 0..400 {
        if s.run("edit.undo", &json!({})).is_err() {
            break;
        }
    }
    assert_eq!(String::from_utf8_lossy(&written(&s)), String::from_utf8_lossy(&start), "undoing everything");
});
