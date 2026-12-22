//! What the engine answers to thousands of inputs, written to files: a refactoring that changes
//! nothing leaves them the same. Not a test of its own (nothing says which answer is right), a
//! tool, as the window's prints (`crates/ui/src/tests/prints.rs`):
//!
//! ```text
//! PYRITE_ANSWERS=before cargo test -p pyrite-engine --release answers -- --ignored
//! (the refactoring)
//! PYRITE_ANSWERS=after cargo test -p pyrite-engine --release answers -- --ignored
//! diff -r before after
//! ```
//!
//! The inputs are the fuzzing corpora (`docs/fuzzing.md`), if any were kept: each reader's, tens
//! of thousands of small files that between them go through all of its code.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;

use crate::Session;
use crate::bases::{base::Base, eval, expr, files, run};
use pyrite_model::Document;
use pyrite_render::{Mode, math, mermaid};

/// The repository's folder.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The texts of a corpus, by their files' names, in order.
fn corpus(name: &str) -> Vec<(String, String)> {
    let Ok(dir) = std::fs::read_dir(root().join("fuzz/corpus").join(name)) else { return Vec::new() };
    let mut all: Vec<(String, String)> = dir
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, std::fs::read_to_string(e.path()).ok()?)))
        .collect();
    all.sort();
    all
}

/// Write the answers to `inputs`: a line each, its name and a hash of the answer.
fn keep(name: &str, inputs: &[(String, String)], answer: impl Fn(&str) -> String + Sync) {
    let to = root().join(std::env::var("PYRITE_ANSWERS").expect("PYRITE_ANSWERS names a folder"));
    std::fs::create_dir_all(&to).unwrap();
    let lines = crate::parallel::map(inputs, &|(file, text): &(String, String)| {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        answer(text).hash(&mut hash);
        format!("{file} {:x}\n", hash.finish())
    });
    std::fs::write(to.join(format!("{name}.txt")), lines.concat()).unwrap();
}

#[test]
#[ignore = "a tool: see the top of the file"]
fn answers_of_the_readers() {
    let measure = |s: &str| s.chars().count() as f32 * 7.0;
    keep("mermaid", &corpus("mermaid"), |t| {
        format!("{:?}", mermaid::render(t, &mermaid::Metrics { font_size: 14.0, line_height: 1.5, measure: &measure }))
    });
    keep("math", &corpus("math"), |t| {
        format!("{:?} {:?} {:?}", math::layout(t, false), math::layout(t, true), math::linear(t))
    });
    keep("css", &corpus("css"), |t| format!("{:?}", pyrite_style::parse_linted(t)));
    keep("query", &corpus("query"), |t| {
        let q = crate::query::Query::parse(t, false);
        format!("{:?} {} {:?}", q.error, q.explain(), q.hits(t))
    });
    keep("html", &corpus("html_paste"), crate::html_paste::to_markdown);
    keep("yaml", &corpus("yaml"), |t| format!("{:?}", pyrite_formats::yaml::parse(t)));
    let notes = corpus("markdown");
    keep("markdown", &notes, |t| {
        let Ok(doc) = Document::from_text(t) else { return String::new() };
        let mut out = String::new();
        for b in &doc.blocks {
            for mode in [Mode::Source, Mode::LivePreview, Mode::Reading] {
                out += &format!("{:?}", pyrite_render::render_line(b, mode, false));
            }
        }
        out
    });
    keep("rendered", &notes, |t| {
        let Ok(doc) = Document::from_text(t) else { return String::new() };
        let mut s = Session::new(doc);
        s.options.strict_line_breaks = t.len() % 3 == 0;
        let caret = t.len() % s.tab.doc.blocks.len().max(1);
        let _ = s.run("select.set", &json!({"anchor": {"block": caret, "off": 0}}));
        ["source", "livePreview", "reading"]
            .map(|mode| {
                s.run("document.render", &json!({"mode": mode})).map_or_else(|e| e.to_string(), |v| v.to_string())
            })
            .concat()
    });
    keep("pdf", &notes, |t| {
        let Ok(doc) = Document::from_text(t) else { return String::new() };
        let options = crate::pdf::Options { page_numbers: t.len() % 2 == 0, ..Default::default() };
        format!("{:?}", crate::pdf::export(&doc, &options).map_err(|e| e.to_string()))
    });
}

/// A base's formulas and views, on notes whose properties come from the input too.
#[test]
#[ignore = "a tool: see the top of the file"]
fn answers_of_the_bases() {
    let rows = |note: &str| {
        let mut row = files::FileRow::new("dir/Note.md");
        row.props = pyrite_formats::text_properties(note);
        row.links = pyrite_formats::extract_wikilinks(note).into_iter().map(|l| l.target).collect();
        let more = ["Other.md", "dir/Third.md", "pic.png"].map(files::FileRow::new);
        files::Files::new([row].into_iter().chain(more).collect(), Default::default())
    };
    keep("formulas", &corpus("base"), |t| {
        let mut parts = t.splitn(3, "\n---\n");
        let (formula, _, note) = (parts.next().unwrap_or(""), parts.next(), parts.next().unwrap_or(""));
        let e = match expr::parse(formula) {
            Ok(e) => e,
            Err(e) => return e,
        };
        let all = rows(note);
        let formulas = eval::Formulas::new();
        let ctx = eval::Ctx::new(&all, &formulas, Some(Arc::from("dir/Note.md")), None, 0);
        format!("{e:?} {:?}", ctx.eval(&e))
    });
    let mut bases = corpus("base_rewrite");
    bases.extend(corpus("base").into_iter().filter_map(|(n, t)| Some((n, t.split("\n---\n").nth(1)?.into()))));
    keep("views", &bases, |t| {
        let Ok(base) = Base::parse(t) else { return String::new() };
        let all = rows("---\nstatus: done\nprice: 3\ntags: [a, b]\ndate: 2026-01-02\n---\n[[Other]]");
        let view = |v| run::run(&base, v, &all, None, 0, if v % 3 == 2 { "o" } else { "" });
        (0..base.views.len().min(6)).map(|v| format!("{:?}", view(v))).collect()
    });
}

/// Vim's keys at random (the same at each run), and searches over a vault of the notes.
#[test]
#[ignore = "a tool: see the top of the file"]
fn answers_of_the_session() {
    const KEYS: &str = "h j k l w b e W B E ge 0 ^ $ gg G f, t, ; , % { } ( ) d c y dd cc yy D C Y x X s S r. J p P u <C-r> . v V <C-v> <Esc> o O i a I A iw aw ip ap i( a( i\" a\" it > < >> << ~ gu gU g~ * # n N /al<CR> ?be<CR> ma `a 'a qa q @a 2 3 1 5 \"a \"_ gv gJ zz :s/a/b/<CR> :%s/e/E/g<CR> :2d<CR> foo <C-a> <C-x> R <C-d> <C-u> <C-o>";
    let keys: Vec<&str> = KEYS.split(' ').collect();
    let inputs: Vec<(String, String)> = (0u64..6000)
        .map(|seed| {
            let mut n = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut next = || {
                n ^= n << 13;
                n ^= n >> 7;
                n ^= n << 17;
                keys[(n % keys.len() as u64) as usize]
            };
            (format!("{seed:04}"), (0..14).map(|_| next()).collect())
        })
        .collect();
    let text = "alpha beta, (gamma \"delta\" epsilon) 12\n\n- one\n- two <b>three</b> alpha\n\tdeep: {x, y}\n\n# Title 007\nlast alpha line";
    keep("vim", &inputs, |typed| {
        let mut s = Session::new(Document::from_text(text).unwrap());
        s.run("editor.setKeymap", &json!({"keymap": "vim"})).unwrap();
        let done = s.run("keys.press", &json!({"keys": typed})).map_err(|e| e.to_string());
        format!("{done:?} {} {:?}", s.tab.doc.plain_text(), s.tab.sel)
    });

    let dir = std::env::temp_dir().join("pyrite-answers");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (i, (_, note)) in corpus("markdown").iter().take(400).enumerate() {
        std::fs::write(dir.join(format!("Note {i:03}.md")), note).unwrap();
    }
    let mut s = Session::new(Document::new());
    s.access = crate::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir})).unwrap();
    use crate::options::SearchSort::{NameAsc, NameDesc, Relevance};
    let queries: Vec<(String, String)> = corpus("query").into_iter().step_by(8).collect();
    keep("search", &queries, |q| {
        let n = q.len();
        let shape = crate::cmd::search::Shape {
            sort: [Relevance, NameAsc, NameDesc][n % 3],
            context: n % 2 == 0,
            explain: true,
            file: None,
        };
        let found = crate::cmd::search::search_shaped(&s, q, n % 5 == 0, 1 + n % 30, shape);
        format!("{:?}", found.map_err(|e| e.to_string()))
    });
    let films = [("still".to_string(), String::new()), ("film".to_string(), "film".to_string())];
    keep("graph", &films, |film| {
        let mut s = Session::new(Document::new());
        s.run("vault.open", &json!({"path": dir})).unwrap();
        format!("{:?}", s.run("graph.exportSvg", &json!({"animate": film == "film"})).map_err(|e| e.to_string()))
    });
    let _ = std::fs::remove_dir_all(&dir);
}
