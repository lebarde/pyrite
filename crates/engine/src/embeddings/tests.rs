use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use serde_json::json;

use super::*;
use crate::vault_map::tests::{opened, paths, subject, vault};
use crate::vault_map::{self, current, shown};

/// A model of `pyrite-embed`'s tests: tiny, its numbers drawn at random.
fn tiny(kind: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../embed/src/tests").join(kind)
}

/// A session on the vault of `dir` that keeps its settings and its models there.
fn keeping(dir: &Path) -> Session {
    let mut s = opened(dir);
    s.embeddings.keep_in(&dir.join("settings"), &dir.join("cache"));
    s
}

const SUBJECTS: [&str; 6] = ["bread", "stars", "garden", "bicycle", "rome", "music"];

/// A server that knows the subject of each note, whatever its words: OpenAI's `POST …/embeddings`. What it was
/// asked is kept, and its vectors have as many numbers as `long` says.
struct Scripted {
    address: String,
    asked: Arc<Mutex<Vec<String>>>,
    long: Arc<AtomicUsize>,
}

fn server() -> Scripted {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/v1", listener.local_addr().unwrap());
    let (asked, long) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicUsize::new(32)));
    let (told, wide) = (Arc::clone(&asked), Arc::clone(&long));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let head: Vec<String> =
                reader.by_ref().lines().map_while(Result::ok).take_while(|l| !l.is_empty()).collect();
            let length =
                head.iter().find_map(|l| l.to_lowercase().strip_prefix("content-length:")?.trim().parse().ok());
            let mut body = vec![0; length.unwrap_or(0)];
            reader.read_exact(&mut body).unwrap();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            let wide = wide.load(Ordering::SeqCst);
            let texts: Vec<&str> = body["input"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
            // Last first: the order is told by `index`.
            let data = texts.iter().enumerate().rev().map(|(i, t)| json!({"index": i, "embedding": vector(t, wide)}));
            let answer = json!({"data": data.collect::<Vec<_>>()}).to_string();
            told.lock().unwrap().push(format!("{}\n{body}", head.join("\n")));
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len())
                .unwrap();
        }
    });
    Scripted { address, asked, long }
}

/// A note's text begins with its title, which says its subject; a question says it as `about …`.
fn vector(text: &str, long: usize) -> Vec<f32> {
    let of = |s: &&str| text.contains(&format!("about {s}"));
    let titled = || {
        let titles = include_str!("../../../atlas/src/tests/notes_en.txt").split("=== ").skip(1);
        let mut heads = titles.filter_map(|n| n.lines().next()?.split_once(" | "));
        heads.find(|(_, t)| text.trim_start_matches("search_document: ").starts_with(t)).map(|(s, _)| s.to_string())
    };
    let own = SUBJECTS.iter().find(|s| of(s)).map(|s| (*s).to_string()).or_else(titled).unwrap_or_default();
    let own = SUBJECTS.iter().position(|s| *s == own);
    let noise = |j: usize| ((text.len() * 31 + j * 17) % 13) as f32 * 0.02;
    (0..long).map(|j| if Some(j) == own { 1.0 } else { 0.3 + noise(j) }).collect()
}

impl Scripted {
    fn asked(&self) -> usize {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    fn connect(&self, s: &mut Session) {
        s.chat.set_connector("Mine", &self.address, Some(crate::chat::Key::new("sk-1"))).unwrap();
        s.run("embeddings.use", &json!({"model": "Mine/nomic-embed", "acceptSending": true})).unwrap();
    }
}

#[test]
fn a_servers_model_draws_the_map() {
    let (dir, _) = vault("served");
    let (mut s, server) = (keeping(&dir), server());
    server.connect(&mut s);
    let map = current(&mut s).unwrap();
    assert_eq!((map.model(), map.regions.len()), ("Mine/nomic-embed", 6));
    let region = |path: &str| map.notes[map.find(path).unwrap()].region;
    for n in &map.notes {
        let same = map.notes.iter().find(|m| subject(&m.id) == subject(&n.id)).unwrap();
        assert_eq!(region(&n.id), region(&same.id), "{}", n.id);
    }
    let first = server.asked.lock().unwrap()[0].clone();
    assert!(first.starts_with("POST /v1/embeddings ") && first.to_lowercase().contains("bearer sk-1"), "{first}");
    assert!(first.contains("\"nomic-embed\"") && first.contains("search_document: "), "{first}");
    // A question goes by its meaning: none of its words is in the notes it finds.
    let r = s.run("map.search", &json!({"query": "xylo about garden"})).unwrap();
    assert!(paths(&r["near"]).iter().take(5).all(|p| subject(p) == "garden"), "{r}");
    // The next session asks nothing again; an edit asks for the note edited, alone.
    let before = server.asked();
    let mut again = keeping(&dir);
    again.chat.set_connector("Mine", &server.address, None).unwrap();
    assert_eq!(current(&mut again).unwrap().model(), "Mine/nomic-embed");
    assert_eq!(server.asked(), before);
    std::fs::write(dir.join("vault/Pedal.md"), "Half pedal, always.").unwrap();
    again.run("vault.refresh", &json!({})).unwrap();
    current(&mut again).unwrap();
    assert_eq!(server.asked(), before + 1);
    assert!(
        server
            .asked
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .contains(r#""input":["search_document: Pedal Half pedal, always."]"#)
    );
    // Another model under the same name gives vectors of another length: all are asked for again.
    server.long.store(24, Ordering::SeqCst);
    std::fs::write(dir.join("vault/Pedal.md"), "Never the pedal.").unwrap();
    again.run("vault.refresh", &json!({})).unwrap();
    current(&mut again).unwrap();
    assert!(again.vault_map.vectors().unwrap().notes.values().all(|k| k.vector.len() == 24));
    // Back to the words.
    again.run("embeddings.use", &json!({"model": ""})).unwrap();
    assert_eq!(current(&mut again).unwrap().model(), "");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A search by meaning asks the model, not the map: which isn't drawn for it. An edit is read before the answer.
#[test]
fn a_search_finds_what_it_means() {
    let (dir, _) = vault("meaning");
    let (mut s, server) = (keeping(&dir), server());
    let e = s.run("search.meaning", &json!({"query": "xylo about garden"})).unwrap_err().to_string();
    assert!(e.contains("no model reads the notes"), "{e}");
    server.connect(&mut s);
    let r = s.run("search.meaning", &json!({"query": " xylo about garden ", "limit": 5})).unwrap();
    let found = paths(&r["results"]);
    assert!(found.len() == 5 && found.iter().all(|p| subject(p) == "garden") && r["waiting"] == false, "{r}");
    assert!(!r["results"][0]["begins"].as_str().unwrap().is_empty());
    assert!(shown(&s).is_none(), "no map for it");
    // The same again asks nothing; after an edit, for the note and the question.
    let before = server.asked();
    s.run("search.meaning", &json!({"query": "xylo about garden"})).unwrap();
    assert_eq!(server.asked(), before);
    std::fs::write(dir.join("vault/Xylo.md"), "All about garden.").unwrap();
    s.run("vault.refresh", &json!({})).unwrap();
    let r = s.run("search.meaning", &json!({"query": "xylo about garden", "limit": 50})).unwrap();
    assert!(paths(&r["results"]).contains(&"Xylo.md".to_string()), "{r}");
    assert_eq!(server.asked(), before + 2);
    // In a window it comes in a moment.
    s.vault_map.background = true;
    let r = s.run("search.meaning", &json!({"query": "about rome"})).unwrap();
    assert!(r["waiting"] == true && paths(&r["results"]).is_empty());
    let work = work(&mut s).unwrap();
    take(&mut s, work.run(&|_, _| true));
    let r = s.run("search.meaning", &json!({"query": "about rome"})).unwrap();
    assert!(r["waiting"] == false && subject(&paths(&r["results"])[0]) == "rome");
    // The pane goes by meaning for words alone, on the whole vault, unless it is turned off.
    let is_for = |s: &Session, q: &str| search::is_for(s, q);
    assert!(is_for(&s, "how to sleep") && !is_for(&s, "ho") && !is_for(&s, "\"how to\"") && !is_for(&s, "-how sleep"));
    assert!(!is_for(&s, "tag:#a sleep") && !is_for(&s, "a OR sleep") && !is_for(&s, "/sle+p/"));
    s.run("search.setMeaning", &json!({})).unwrap();
    assert!(!is_for(&s, "how to sleep"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// One of the offered, downloaded by other means, is taken from its folder; its weights may be others.
#[test]
fn an_offered_model_is_taken_from_a_folder_too() {
    let (dir, _) = vault("by-hand");
    let mut s = keeping(&dir);
    let folder = dir.join("elsewhere").join(offered::ALL[0].id);
    std::fs::create_dir_all(&folder).unwrap();
    for f in here::NEEDED {
        std::fs::copy(tiny("table").join(f), folder.join(f)).unwrap();
    }
    s.run("embeddings.addFolder", &json!({"path": folder.to_string_lossy()})).unwrap();
    let row = s.embedding_models().into_iter().find(|r| r.model == offered::ALL[0].id).unwrap();
    assert!(row.here && row.current && row.kind == "offered");
    assert!(current(&mut s).unwrap().model().starts_with(&format!("{}@", offered::ALL[0].id)));
    assert!(s.run("embeddings.addFolder", &json!({"path": folder.to_string_lossy()})).is_err(), "it is here already");
    s.run("embeddings.remove", &json!({"model": offered::ALL[0].id})).unwrap();
    assert!(folder.join("config.json").exists() && s.embedding_model().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Notes go to a server only after a yes, and only those of the vault it was given for.
#[test]
fn a_server_is_for_one_vault() {
    let (dir, _) = vault("consent");
    let (mut s, server) = (keeping(&dir), server());
    s.chat.set_connector("Mine", &server.address, None).unwrap();
    let e = s.run("embeddings.use", &json!({"model": "Mine/x"})).unwrap_err().to_string();
    assert!(e.contains("acceptSending"), "{e}");
    assert!(s.run("embeddings.use", &json!({"model": "Other/x", "acceptSending": true})).is_err(), "no such connector");
    s.run("embeddings.use", &json!({"model": "Mine/x", "acceptSending": true})).unwrap();
    assert_eq!(s.embedding_model(), Some("Mine/x"));
    let other = dir.join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("Private.md"), "Not for you.").unwrap();
    s.run("vault.open", &json!({"path": other.to_str().unwrap()})).unwrap();
    assert_eq!(s.embedding_model(), None);
    current(&mut s).unwrap();
    assert_eq!(server.asked(), 0);
    // Nor does a vault say it: its own files hold no such choice.
    let options = std::fs::read_to_string(dir.join("vault/.pyrite/options.json")).unwrap_or_default();
    assert!(!options.contains("Mine/x"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_server_that_fails_is_told_once() {
    let (dir, _) = vault("fails");
    let mut s = keeping(&dir);
    // Nobody listens there any more.
    let address = format!("http://{}/v1", TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap());
    s.chat.set_connector("Gone", &address, Some(crate::chat::Key::new("sk-secret"))).unwrap();
    s.run("embeddings.use", &json!({"model": "Gone/x", "acceptSending": true})).unwrap();
    let e = s.run("map.regions", &json!({})).unwrap_err().to_string();
    assert!(e.contains(&address) && !e.contains("sk-secret"), "{e}");
    assert!(work(&mut s).is_none(), "not again for the same notes");
    let told = s.run("embeddings.list", &json!({})).unwrap();
    assert!(told["problem"].as_str().unwrap().contains(&address));
    // Chosen again, it is tried again.
    s.run("embeddings.use", &json!({"model": "Gone/x", "acceptSending": true})).unwrap();
    assert!(work(&mut s).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_is_a_model_when_it_works() {
    let (dir, _) = vault("folder");
    let mut s = keeping(&dir);
    let add =
        |s: &mut Session, folder: &Path| s.run("embeddings.addFolder", &json!({"path": folder.to_str().unwrap()}));
    let e = add(&mut s, &dir).unwrap_err().to_string();
    assert!(e.contains("config.json"), "{e}");
    let r = add(&mut s, &tiny("bert")).unwrap();
    assert_eq!(r["current"], json!("bert"));
    let map = current(&mut s).unwrap();
    assert!(map.model().starts_with("bert@") && s.embeddings.is_loaded(), "{}", map.model());
    // For every vault, and the next session.
    assert_eq!(keeping(&dir).embedding_model(), Some("bert"));
    // One that can't be run says why, and changes nothing.
    let bad = dir.join("bad");
    std::fs::create_dir_all(&bad).unwrap();
    for f in here::NEEDED {
        std::fs::copy(tiny("bert").join(f), bad.join(f)).unwrap();
    }
    let config = std::fs::read_to_string(bad.join("config.json")).unwrap().replace("\"bert\"", "\"mamba\"");
    std::fs::write(bad.join("config.json"), config).unwrap();
    let e = add(&mut s, &bad).unwrap_err().to_string();
    assert!(e.contains("mamba") && s.embedding_model() == Some("bert"), "{e}");
    // Taken off the list: the person's files stay.
    s.run("embeddings.remove", &json!({"model": "bert"})).unwrap();
    assert!(s.embedding_model().is_none() && tiny("bert").join("config.json").exists());
    assert_eq!(current(&mut s).unwrap().model(), "");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A model whose folder was put among the downloaded ones is found; removed, its files go.
#[test]
fn a_downloaded_model_is_deleted_when_removed() {
    let (dir, _) = vault("downloaded");
    let mut s = keeping(&dir);
    let home = s.embeddings.home().unwrap().join("tiny-one");
    std::fs::create_dir_all(&home).unwrap();
    for f in here::NEEDED {
        std::fs::copy(tiny("table").join(f), home.join(f)).unwrap();
    }
    let listed = |s: &Session| s.embedding_models().iter().any(|r| r.model == "tiny-one" && r.here);
    assert!(listed(&s));
    s.run("embeddings.use", &json!({"model": "tiny-one"})).unwrap();
    s.run("embeddings.remove", &json!({"model": "tiny-one"})).unwrap();
    assert!(!listed(&s) && !home.exists() && s.embedding_model().is_none());
    for bad in ["../vault", "", ".", "..", "nowhere", "/etc"] {
        assert!(s.run("embeddings.remove", &json!({"model": bad})).is_err(), "{bad}");
        assert!(s.run("embeddings.download", &json!({"model": bad, "acceptNetwork": true})).is_err(), "{bad}");
    }
    assert!(dir.join("vault").exists());
    let e = s.run("embeddings.download", &json!({"model": offered::ALL[0].id})).unwrap_err().to_string();
    assert!(e.contains("acceptNetwork"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// In a window: the words' map first, the model's once the notes are read, and a stopped reading goes on where it was.
#[test]
fn a_window_shows_the_words_map_until_the_model_has_read() {
    let (dir, _) = vault("beside");
    let mut s = keeping(&dir);
    s.vault_map.background = true;
    // The model is tried beside the window too, before it is used.
    s.run("embeddings.addFolder", &json!({"path": tiny("table").to_str().unwrap()})).unwrap();
    assert_eq!(s.embedding_model(), None);
    let errand = s.embeddings.errand.take().unwrap();
    let result = errand.run(&dir, &|_, _| true);
    settle(&mut s, errand, result).unwrap();
    let draw = |s: &mut Session| {
        if let Some(done) = vault_map::work(s).and_then(|w| w.run(&|_| true)) {
            vault_map::take(s, done);
        }
        shown(s).unwrap().model().to_string()
    };
    assert_eq!(draw(&mut s), "");
    let stopped = work(&mut s).unwrap().run(&|_, _| false);
    take(&mut s, stopped);
    assert_eq!(draw(&mut s), "", "nothing was read");
    let done = work(&mut s).unwrap().run(&|_, _| true);
    take(&mut s, done);
    assert!(work(&mut s).is_none());
    assert!(draw(&mut s).starts_with("table@"));
    // A question is placed by its words at once, then by the model.
    s.run("map.search", &json!({"query": "bread and the oven"})).unwrap();
    assert!(s.vault_map.question.is_some());
    let done = work(&mut s).unwrap().run(&|_, _| true);
    take(&mut s, done);
    assert!(work(&mut s).is_none() && s.embeddings.asked.is_none() && s.embeddings.is_loaded());
    // What was read for a vault that is no longer open is dropped.
    s.run("map.search", &json!({"query": "bread"})).unwrap();
    let late = work(&mut s).unwrap();
    s.run("embeddings.use", &json!({"model": ""})).unwrap();
    let late = late.run(&|_, _| true);
    take(&mut s, late);
    assert_eq!(draw(&mut s), "");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_model_that_rests_leaves_the_memory() {
    let (dir, _) = vault("rests");
    let mut s = keeping(&dir);
    s.run("embeddings.addFolder", &json!({"path": tiny("table").to_str().unwrap()})).unwrap();
    current(&mut s).unwrap();
    let minutes = |n: u64| std::time::Duration::from_secs(n * 60);
    let rested = |s: &mut Session, n: u64| s.embeddings.loaded.as_mut().unwrap().2 -= minutes(n);
    assert!(s.embeddings.let_rest().is_some_and(|left| left <= minutes(REST_MINUTES)) && s.embeddings.is_loaded());
    // The person says how long, in their settings: nothing is read again for it. 0: until Pyrite closes.
    for refused in [json!({"minutes": MAX_REST_MINUTES + 1}), json!({"minutes": -1}), json!({})] {
        assert!(s.run("embeddings.setRest", &refused).is_err(), "{refused}");
    }
    rested(&mut s, REST_MINUTES);
    s.run("embeddings.setRest", &json!({"minutes": 0})).unwrap();
    assert!(s.embeddings.let_rest().is_none() && s.embeddings.is_loaded());
    assert_eq!(keeping(&dir).embeddings.rest_minutes(), 0);
    s.run("embeddings.setRest", &json!({"minutes": REST_MINUTES + 1})).unwrap();
    assert!(s.embeddings.let_rest().is_some_and(|left| left <= minutes(1)) && s.embeddings.is_loaded());
    assert!(work(&mut s).is_none());
    // At work, it doesn't rest, however long that takes.
    rested(&mut s, 5);
    s.embeddings.reading = Some((1, 2));
    assert!(s.embeddings.let_rest().is_some() && s.embeddings.is_loaded());
    s.embeddings.reading = None;
    assert!(s.embeddings.let_rest().is_none() && !s.embeddings.is_loaded());
    // It comes back when it is needed, and leaves when another way is chosen, whatever was said.
    s.run("embeddings.setRest", &json!({"minutes": 0})).unwrap();
    s.run("map.search", &json!({"query": "bread"})).unwrap();
    current(&mut s).unwrap();
    assert!(s.embeddings.is_loaded());
    s.run("embeddings.use", &json!({"model": ""})).unwrap();
    assert!(!s.embeddings.is_loaded());
    let _ = std::fs::remove_dir_all(&dir);
}

/// What a page of a model says to put before a text, by its name.
#[test]
fn some_models_want_words_before_a_text() {
    assert_eq!(here::before("multilingual-e5-small"), Some(("passage: ", "query: ")));
    assert_eq!(here::before("nomic-embed-text:latest").map(|b| b.1), Some("search_query: "));
    assert_eq!(here::before("bge-m3"), None);
}

/// The models offered are where they are said to be: goes on the network, and downloads them all.
#[test]
#[ignore]
fn the_models_offered_are_there() {
    let home = std::env::temp_dir().join(format!("pyrite-models-{}", std::process::id()));
    for m in offered::ALL {
        let bytes = AtomicUsize::new(0);
        let go = |done: u64, all: u64| {
            assert!(done <= all);
            bytes.store(all as usize, Ordering::Relaxed);
            true
        };
        assert_eq!(download(m.id, &home, &go).unwrap(), m.id);
        let tokenizer = std::fs::metadata(home.join(m.id).join("tokenizer.json")).unwrap().len();
        let whole = (bytes.load(Ordering::Relaxed) as u64 + tokenizer) / 1_000_000;
        assert!(whole.abs_diff(m.megabytes as u64) <= 1, "{}: {whole} MB", m.id);
    }
    let _ = std::fs::remove_dir_all(&home);
}
