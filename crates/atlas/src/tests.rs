//! The map judged on notes whose subjects are known (`tests/notes_*.txt`, our own texts): are neighbours
//! of the same subject, are the regions the subjects, does it stay put.
//!
//! `judge` (`cargo test --release -p pyrite-atlas judge -- --ignored --nocapture`) does the same on a folder of one's own, `PYRITE_ATLAS_NOTES`, and draws the maps there: files
//! `LANGUAGE….txt` in the same form as ours.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use crate::atlas::{Atlas, Read};
use crate::given::Given;
use crate::near::nearest;
use crate::place::far;
use crate::weigh::Text;

pub(crate) struct Known {
    lang: String,
    subject: String,
    title: String,
    body: String,
}

fn known(lang: &str, text: &str) -> Vec<Known> {
    let one = |note: &str| {
        let (head, body) = note.split_once('\n').unwrap_or((note, ""));
        let (subject, title) = head.split_once(" | ").unwrap_or(("", head));
        Known { lang: lang.into(), subject: subject.trim().into(), title: title.trim().into(), body: body.into() }
    };
    text.split("=== ").skip(1).map(one).collect()
}

fn ours(langs: &[&str]) -> Vec<Known> {
    let texts = [("en", include_str!("tests/notes_en.txt")), ("fr", include_str!("tests/notes_fr.txt"))];
    texts.iter().filter(|(l, _)| langs.contains(l)).flat_map(|(l, t)| known(l, t)).collect()
}

fn read(k: &Known) -> Read {
    let (heads, body): (Vec<&str>, Vec<&str>) = k.body.lines().partition(|l| l.starts_with('#'));
    Read { title: k.title.clone(), tags: Vec::new(), headings: heads.join("\n"), body: body.join("\n") }
}

fn list(count: usize) -> Vec<(String, u64)> {
    (0..count).map(|i| (format!("{i:05}.md"), 1)).collect()
}

fn drawn(notes: &[Known]) -> Atlas {
    Atlas::of(&list(notes.len()), &|i| notes.get(i).map(read), None, None, &|_| true).unwrap()
}

/// How good a map is.
#[derive(Debug)]
struct Marks {
    /// Of a note's nearest ones, the share that are of its subject: the first, the five first.
    first: f64,
    five: f64,
    /// The same of its five neighbours on the map.
    on_map: f64,
    /// The same of the five nearest ones in the other language.
    abroad: f64,
    /// How much regions and subjects say the same, 0 to 1 (normalised mutual information).
    regions: f64,
}

fn marks(notes: &[Known], map: &Atlas) -> Marks {
    let every = || 0..notes.len();
    let share = |i: usize, js: Vec<usize>| {
        js.iter().filter(|j| notes[**j].subject == notes[i].subject).count() as f64 / js.len().max(1) as f64
    };
    let mean = |f: &dyn Fn(usize) -> f64| every().map(f).sum::<f64>() / notes.len() as f64;
    let near = |i: usize, n: usize| map.nearest(i, n, |_| true).iter().map(|x| x.0 as usize).collect::<Vec<_>>();
    let beside = |i: usize| {
        let mut all: Vec<usize> = every().filter(|j| *j != i).collect();
        let away = |j: &usize| far(map.notes[i].at, map.notes[*j].at);
        all.sort_by(|a, b| away(a).total_cmp(&away(b)));
        all.truncate(5);
        all
    };
    let abroad = |i: usize| {
        let found = nearest(&map.vectors.own, &map.vectors.own[i], 5, |j| notes[j].lang != notes[i].lang);
        share(i, found.iter().map(|x| x.0 as usize).collect())
    };
    Marks {
        first: mean(&|i| share(i, near(i, 1))),
        five: mean(&|i| share(i, near(i, 5))),
        on_map: mean(&|i| share(i, beside(i))),
        abroad: mean(&abroad),
        regions: agreement(&every().map(|i| (&*notes[i].subject, map.notes[i].region)).collect::<Vec<_>>()),
    }
}

fn agreement(pairs: &[(&str, Option<u16>)]) -> f64 {
    let n = pairs.len() as f64;
    let (mut a, mut b, mut both) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    for (x, y) in pairs {
        *a.entry(*x).or_insert(0.0) += 1.0 / n;
        *b.entry(*y).or_insert(0.0) += 1.0 / n;
        *both.entry((*x, *y)).or_insert(0.0) += 1.0 / n;
    }
    let spread = |p: f64| -p * p.ln();
    let whole: f64 = a.values().copied().map(spread).sum::<f64>() + b.values().copied().map(spread).sum::<f64>();
    let shared: f64 = both.iter().map(|((x, y), p): (&(&str, Option<u16>), &f64)| p * (p / (a[x] * b[y])).ln()).sum();
    2.0 * shared / whole.max(1e-9)
}

/// What the map is for. The floors are a little under what it does (measured in `docs/semantic-map.md`): a change
/// that lowers them made it worse.
#[test]
fn neighbours_speak_of_the_same_thing() {
    for (langs, [first, five, on_map, abroad, regions]) in [
        (&["fr"][..], [0.8, 0.65, 0.6, 0.0, 0.7]),
        (&["en"], [0.8, 0.65, 0.6, 0.0, 0.7]),
        (&["fr", "en"], [0.9, 0.8, 0.75, 0.7, 0.7]),
    ] {
        let notes = ours(langs);
        let map = drawn(&notes);
        let m = marks(&notes, &map);
        println!("{langs:?} {} regions {m:?}", map.regions.len());
        assert!(m.first >= first && m.five >= five && m.on_map >= on_map, "{langs:?} {m:?}");
        assert!(m.abroad >= abroad && m.regions >= regions, "{langs:?} {m:?}");
        assert!((5..=10).contains(&map.regions.len()), "{langs:?}: {} regions for 6 subjects", map.regions.len());
    }
}

/// A region is named by a word of its subject.
#[test]
fn regions_are_named_by_what_sets_them_apart() {
    let map = drawn(&ours(&["en"]));
    let names: Vec<String> = map.regions.iter().map(|r| r.named.words.join(" ").to_lowercase()).collect();
    for one_of in [&["dough", "loaf", "flour"][..], &["telescope", "moon", "star"], &["senate", "empire", "republic"]] {
        assert!(names.iter().any(|n| one_of.iter().any(|w| n.contains(w))), "{one_of:?} in {names:?}");
    }
}

/// The same vault gives the same map, to the bit, on every machine: this number is the same on all.
/// When a change to the drawing changes it, change `store::MAGIC` too: the maps kept are drawn again.
#[test]
fn the_same_notes_give_the_same_map_everywhere() {
    let bytes = drawn(&ours(&["fr", "en"])).to_bytes();
    let sum = bytes.last_chunk::<8>().map(|b| u64::from_le_bytes(*b)).unwrap();
    assert_eq!(sum, GOLDEN, "{sum:#x}");
}

const GOLDEN: u64 = 0x265b_f294_4935_0c39;

#[test]
fn an_edit_moves_no_other_note() {
    let mut notes = ours(&["en", "fr"]);
    let before = drawn(&notes);
    let mut list = list(notes.len());
    // One changes subject, one is a little longer, one is gone, one is new, one has another name.
    let slugs = notes.iter().position(|n| n.title == "Slugs").unwrap();
    let moon = notes.iter().position(|n| n.title == "Moon map").unwrap();
    notes[slugs].title = "Saturn".into();
    notes[slugs].body = "The telescope on a planet, its rings, a moon, the sky full of stars.".into();
    notes[moon].body.push_str(" Seen again in the telescope.");
    (list[slugs].1, list[moon].1) = (2, 2);
    let gone = list.pop().unwrap().0;
    list.push(("99998 new.md".into(), 1));
    let renamed = list[3].0.clone();
    list[3].0 = "00003 with another name.md".into();
    // (Its title too: it said another subject, and a title counts for much.)
    notes.last_mut().unwrap().title = "Loaf".into();
    notes.last_mut().unwrap().body = "Knead the dough, bake the loaf, flour everywhere.".into();
    let after = Atlas::of(&list, &|i| notes.get(i).map(read), None, Some(&before), &|_| true).unwrap();
    assert_eq!(after.changes(), 5, "two edited, one renamed, one new, one gone");
    for n in &after.notes {
        let Some(old) = before.find(&n.id).map(|i| &before.notes[i]).filter(|o| o.id != list[slugs].0) else {
            continue;
        };
        assert_eq!((n.at, n.region), (old.at, old.region), "{}", n.id);
    }
    let at = |map: &Atlas, id: &str| map.notes[map.find(id).unwrap()].at;
    assert!(after.find(&gone).is_none() && after.find(&renamed).is_none());
    assert_eq!(at(&after, &list[3].0), at(&before, &renamed), "a note renamed keeps its place");
    let subject_near = |id: &str, subject: &str| {
        let own = at(&after, id);
        let mut all: Vec<usize> = (0..after.notes.len()).filter(|i| after.notes[*i].id != id).collect();
        all.sort_by(|a, b| far(after.notes[*a].at, own).total_cmp(&far(after.notes[*b].at, own)));
        all.iter().take(5).filter(|i| notes[**i].subject == subject).count() >= 3
    };
    assert!(subject_near(&list[slugs].0, "stars") && subject_near("99998 new.md", "bread"));
    // No two dots in one place.
    for (i, a) in after.notes.iter().enumerate() {
        assert!(after.notes.iter().skip(i + 1).all(|b| far(a.at, b.at) > 5.0), "{}", a.id);
    }
}

/// Much changed: the map is drawn again, and people still find their way.
#[test]
fn a_map_drawn_again_is_recognisable() {
    let notes = ours(&["en", "fr"]);
    let before = drawn(&notes);
    let mut list = list(notes.len());
    list.iter_mut().step_by(3).for_each(|n| n.1 = 2);
    let after = Atlas::of(&list, &|i| notes.get(i).map(read), None, Some(&before), &|_| true).unwrap();
    assert_eq!(after.changes(), 0, "drawn whole");
    let wide = before.notes.iter().map(|n| far(n.at, (0.0, 0.0))).fold(0.0, f32::max);
    let mut moved: Vec<f32> = before.notes.iter().zip(&after.notes).map(|(a, b)| far(a.at, b.at) / wide).collect();
    moved.sort_by(f32::total_cmp);
    assert!(moved[moved.len() / 2] < 0.15, "half the notes moved by {} of the map's radius", moved[moved.len() / 2]);
    let same_hue = before.notes.iter().zip(&after.notes).filter(|(a, b)| {
        let hue = |m: &Atlas, r: Option<u16>| r.map(|r| m.regions[usize::from(r)].hue);
        hue(&before, a.region) == hue(&after, b.region)
    });
    assert!(same_hue.count() * 10 >= notes.len() * 8, "the regions keep their colours");
}

#[test]
fn a_vault_of_few_notes_or_of_empty_ones_has_a_map() {
    for count in [0, 1, 2, 3, 4, 5, 9] {
        let notes: Vec<Known> = ours(&["en"]).into_iter().take(count).collect();
        let map = drawn(&notes);
        assert_eq!(map.notes.len(), count);
        assert!(map.notes.iter().all(|n| n.at.0.is_finite() && n.at.1.is_finite()));
    }
    // Nothing in them, or nothing that says anything; and one note alone in its kind.
    let mut notes = ours(&["en"]);
    for n in notes.iter_mut().take(6) {
        (n.title, n.body) = ("2026-12-24".into(), "the of and 12".into());
    }
    (notes[7].title, notes[7].body) = ("Zyx".into(), "qwv zzk bbn".into());
    let map = drawn(&notes);
    let empty = |i: usize| map.notes[i].region.is_none() && !map.nearest(i, 5, |_| true).iter().any(|n| n.1 > 0.0);
    assert!((0..6).all(empty) && empty(7));
    let sea = map.notes[..6].iter().map(|n| n.at.1).fold(f32::MAX, f32::min);
    let rest = map.notes[8..].iter().map(|n| n.at.1).fold(f32::MIN, f32::max);
    assert!(sea > rest, "the empty ones lie apart, under the map");
    // Every one of them empty.
    let blank: Vec<Known> = (0..30).map(|_| known("en", "=== x | 1\n").remove(0)).collect();
    assert!(drawn(&blank).regions.is_empty());
}

#[test]
fn bytes_that_were_touched_are_no_map() {
    let map = drawn(&ours(&["en"]));
    let bytes = map.to_bytes();
    assert_eq!(Atlas::from_bytes(&bytes).as_ref(), Some(&map), "it comes back as it was");
    assert_eq!(Atlas::from_bytes(&[]), None);
    for i in (0..bytes.len()).step_by(997) {
        let mut touched = bytes.clone();
        touched[i] ^= 1;
        assert_eq!(Atlas::from_bytes(&touched), None, "{i}");
        assert_eq!(Atlas::from_bytes(&bytes[..i]), None, "{i}");
    }
}

/// Vectors of a model that knows both languages: a subject is one region in both.
#[test]
fn vectors_from_elsewhere_draw_the_map() {
    let notes = ours(&["fr", "en"]);
    let subjects: Vec<&str> = notes.iter().map(|n| &*n.subject).collect::<BTreeSet<_>>().into_iter().collect();
    // (All leaning one way, as a model's do, and one missing.)
    let of = |i: usize| {
        let subject = &notes.get(i)?.subject;
        let s = subjects.iter().position(|s| s == subject)?;
        let own = |j: usize| if j == s { 1.0 } else { 0.0 };
        (i != 5).then(|| (0..100).map(|j| 5.0 + own(j) + ((i * 7 + j * 13) % 11) as f32 * 0.02).collect())
    };
    let given = Given { model: "scripted", of: &of };
    let read = |i: usize| notes.get(i).map(read);
    let map = Atlas::of(&list(notes.len()), &read, Some(&given), None, &|_| true).unwrap();
    let m = marks(&notes, &map);
    assert!(m.first > 0.98 && m.abroad > 0.95 && m.regions > 0.95 && map.regions.len() == 6, "{m:?}");
    assert_eq!(map.notes[5].region, map.notes[4].region, "without a vector, it stands by its words");
    assert_eq!(Atlas::from_bytes(&map.to_bytes()), Some(map.clone()));
    let near = map.nearest_to(&Text { body: "levain et farine", ..Text::default() }, 5);
    assert!(near.iter().filter(|n| notes[n.0 as usize].subject == "bread").count() >= 4, "{near:?}");
    // Vectors that are none: the words do.
    for bad in [vec![], vec![f32::NAN; 100], vec![0.0; 100]] {
        let of = |_: usize| Some(bad.clone());
        let map = Atlas::of(&list(9), &read, Some(&Given { model: "bad", of: &of }), None, &|_| true).unwrap();
        assert!(map.notes.iter().all(|n| n.at.0.is_finite()));
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(24))]
    /// Whatever the notes say, each has a place.
    #[test]
    fn any_notes_have_a_map(texts in proptest::collection::vec("[a-d ]{0,12}|.{0,20}", 0..40)) {
        let read = |i: usize| texts.get(i).map(|t| Read { title: t.clone(), body: t.clone(), ..Read::default() });
        let map = Atlas::of(&list(texts.len()), &read, None, None, &|_| true).unwrap();
        assert!(map.notes.iter().all(|n| n.at.0.is_finite() && n.at.1.is_finite()));
        assert!(Atlas::from_bytes(&map.to_bytes()).is_some());
    }
}

/// The notes' vectors by the model of a folder (`PYRITE_ATLAS_MODEL`).
fn turned(notes: &[Known], folder: &std::path::Path) -> Vec<Option<Vec<f32>>> {
    let file = |name: &str| std::fs::read(folder.join(name)).ok();
    let (config, tokenizer, weights) = (file("config.json"), file("tokenizer.json"), file("model.safetensors"));
    let (modules, pooling) = (file("modules.json"), file("1_Pooling/config.json"));
    let files = pyrite_embed::Files {
        config: &config.unwrap(),
        tokenizer: &tokenizer.unwrap(),
        weights: &weights.unwrap(),
        modules: modules.as_deref(),
        pooling: pooling.as_deref(),
        prompts: None,
    };
    let before = std::env::var("PYRITE_ATLAS_PROMPT").unwrap_or_default();
    let model = pyrite_embed::Model::read(&files).unwrap().with_prompts(&before, "");
    let texts: Vec<String> = notes.iter().map(|k| format!("{}\n{}", k.title, k.body)).collect();
    model.embed_all(&texts, &|| true).unwrap().into_iter().map(Result::unwrap).collect()
}

#[test]
#[ignore]
fn judge() {
    let dir = std::path::PathBuf::from(std::env::var("PYRITE_ATLAS_NOTES").unwrap());
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().path()).collect();
    files.retain(|f| f.extension().is_some_and(|e| e == "txt"));
    files.sort();
    let all = || {
        files
            .iter()
            .flat_map(|f| known(&f.file_stem().unwrap().to_string_lossy()[..2], &std::fs::read_to_string(f).unwrap()))
    };
    for langs in [&["fr"][..], &["en"], &["fr", "en"]] {
        let notes: Vec<Known> = all().filter(|k| langs.contains(&&*k.lang)).collect();
        let vectors = std::env::var("PYRITE_ATLAS_MODEL").ok().map(|m| turned(&notes, std::path::Path::new(&m)));
        let of = |i: usize| vectors.as_ref()?.get(i)?.clone();
        let given = vectors.is_some().then_some(Given { model: "judged", of: &of });
        let map = Atlas::of(&list(notes.len()), &|i| notes.get(i).map(read), given.as_ref(), None, &|_| true).unwrap();
        println!(
            "{} {} notes, {} regions, {:.3?}",
            langs.join("+"),
            notes.len(),
            map.regions.len(),
            marks(&notes, &map)
        );
        for r in map.regions.iter().filter(|_| std::env::var("NAMES").is_ok()) {
            println!(
                "  {:3} {}   [{}]",
                r.named.notes,
                r.named.words.join(", "),
                r.parts.iter().map(|p| p.words.join(" ")).collect::<Vec<_>>().join(" | ")
            );
        }
        std::fs::write(dir.join(format!("{}.svg", langs.join("+"))), picture(&notes, &map)).unwrap();
    }
}

/// The map as a picture, the notes coloured by the subject they are known to have.
fn picture(notes: &[Known], map: &Atlas) -> String {
    const TINTS: [&str; 8] = ["#e8b7a0", "#a9c8e6", "#cdb6e3", "#e6d08e", "#a8d8bc", "#e6b0c6", "#9fd4d6", "#c9d49a"];
    let wide = map.notes.iter().map(|n| n.at.0.abs().max(n.at.1.abs())).fold(0.0, f32::max) + 80.0;
    let side = 2.0 * wide;
    let mut o = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='-{wide} -{wide} {side} {side}' width='1300' height='1300'><rect x='-{wide}' y='-{wide}' width='{side}' height='{side}' fill='#f4f6f8'/>"
    );
    for (r, land) in map.regions.iter().zip(&map.lands) {
        let line =
            |c: &Vec<(f32, f32)>| c.iter().map(|p| format!("{:.1} {:.1}", p.0, p.1)).collect::<Vec<_>>().join("L");
        let d: String = land.coasts.iter().map(|c| format!("M{}Z", line(c))).collect();
        let _ = write!(
            o,
            "<path d='{d}' fill='{}' fill-opacity='.5' fill-rule='evenodd' stroke='#777'/>",
            TINTS[usize::from(r.hue)]
        );
    }
    let subjects: Vec<&str> = notes.iter().map(|n| &*n.subject).collect::<BTreeSet<_>>().into_iter().collect();
    for (n, k) in map.notes.iter().zip(notes) {
        let s = subjects.binary_search(&&*k.subject).unwrap();
        let _ = write!(
            o,
            "<circle cx='{:.1}' cy='{:.1}' r='4' fill='hsl({},75%,{}%)'/>",
            n.at.0,
            n.at.1,
            s * 360 / subjects.len(),
            30 + s % 2 * 20
        );
    }
    let em = side / 1300.0;
    for r in &map.regions {
        for (k, word) in r.named.words.iter().enumerate() {
            let size = if k == 0 { 22.0 } else { 13.0 } * em;
            let (x, y) = (r.named.middle.0, r.named.middle.1 + k as f32 * 18.0 * em);
            let _ = write!(
                o,
                "<text x='{x}' y='{y}' font-size='{size}' text-anchor='middle' font-family='sans-serif'>{word}</text>"
            );
        }
    }
    o + "</svg>"
}
