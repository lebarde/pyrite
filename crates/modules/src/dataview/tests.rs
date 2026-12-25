//! Queries over a small vault, their answers as the documentation describes them.

use std::sync::Arc;

use pyrite_extend::{Note, Sight, Vault, Widget};
use serde_json::{Value as Json, json};

use super::{answer, show};
use crate::shared::day;

fn sight() -> Sight {
    let notes = [
        (
            "Games/LoL.md",
            "---\nstarted: 2021-05-16\ntype: game\nrating: 7\n---\n#games/mobas\nlength:: 7 hours\nstudio:: [[Riot]]\n",
        ),
        (
            "Games/Pillars.md",
            "---\nstarted: 2022-04-21\ntype: game\nrating: 9\naliases: [PoE 2]\n---\n#games/crpg see [[LoL]]\nplayed:: 2022-05-01\nplayed:: 2022-06-01\n",
        ),
        (
            "Games/finished/Stardew.md",
            "---\nstarted: 2021-04-04\nfinished: 2021-05-04\ntype: game\n---\n#games/simulation and [[Dashboard]]\n",
        ),
        (
            "Dashboard.md",
            "**Next Line**:: Read more\n[[LoL]] [[Pillars]]\n- [ ] tidy up [due:: 2026-12-20]\n  - [x] kitchen #home\n  - [ ] Bedroom [urgent:: true]\n- [x] rest ✅2026-12-01\n",
        ),
        ("People/Riot.md", "---\ntype: studio\nfounded: 2006\n---\n"),
        ("Journal/2026-12-24.md", "type:: day\n- [/] halfway\n"),
    ];
    let note = |(i, (p, t)): (usize, &(&str, &str))| {
        let modified = day(2026, 12, 20 + u32::try_from(i).unwrap());
        Arc::new(Note { modified: Some(modified), created: Some(modified), ..Note::of(p, t) })
    };
    Sight {
        vault: Arc::new(Vault::new(notes.iter().enumerate().map(note).collect())),
        note: Some("Dashboard.md".into()),
        now: day(2026, 12, 24) + 10 * pyrite_value::MS_HOUR,
        ..Sight::default()
    }
}

fn ask(q: &str) -> Json {
    answer(q, &sight()).unwrap_or_else(|e| panic!("{q}: {e}"))
}

/// The rows' ids, or their values when they have some.
fn rows(q: &str) -> Vec<Json> {
    let a = ask(q);
    a["rows"].as_array().unwrap().iter().map(|r| r.get("values").unwrap_or(&r["id"]).clone()).collect()
}

/// An expression's value, in the note Dashboard.
fn value(e: &str) -> Json {
    rows(&format!("TABLE WITHOUT ID {e} FROM \"Dashboard\"")).remove(0)[0].clone()
}

#[test]
fn sources_say_which_notes() {
    assert_eq!(rows("LIST FROM #games"), ["Games/LoL.md", "Games/Pillars.md", "Games/finished/Stardew.md"]);
    assert_eq!(rows("LIST FROM #games/mobas OR #games/crpg"), ["Games/LoL.md", "Games/Pillars.md"]);
    assert_eq!(rows("LIST FROM \"Games/finished\""), ["Games/finished/Stardew.md"]);
    assert_eq!(rows("LIST FROM \"People/Riot\""), ["People/Riot.md"]);
    assert_eq!(rows("LIST FROM [[LoL]]"), ["Dashboard.md", "Games/Pillars.md"]);
    assert_eq!(rows("LIST FROM [[]]"), ["Games/finished/Stardew.md"]);
    assert_eq!(rows("LIST FROM outgoing([[Dashboard]]) and !#games/crpg"), ["Games/LoL.md"]);
    assert_eq!(rows("LIST FROM -#games and -\"Journal\""), ["Dashboard.md", "People/Riot.md"]);
}

#[test]
fn steps_run_in_the_order_written() {
    assert_eq!(rows("LIST FROM #games SORT rating DESC LIMIT 1"), ["Games/Pillars.md"]);
    assert_eq!(rows("LIST FROM #games LIMIT 1 SORT rating DESC"), ["Games/LoL.md"]);
    assert_eq!(rows("LIST FROM #games WHERE rating > 7"), ["Games/Pillars.md"]);
    assert_eq!(
        rows("TABLE WITHOUT ID key, length(rows), rows.file.name GROUP BY type"),
        [
            json!([null, 1.0, ["Dashboard"]]),
            json!(["day", 1.0, ["2026-12-24"]]),
            json!(["game", 3.0, ["LoL", "Pillars", "Stardew"]]),
            json!(["studio", 1.0, ["Riot"]]),
        ]
    );
    assert_eq!(
        rows("LIST WITHOUT ID length(rows) + \" pages of type \" + key GROUP BY type SORT key DESC LIMIT 1"),
        [json!(["1 pages of type studio"])]
    );
    assert_eq!(
        rows("TABLE WITHOUT ID file.name, played FROM #games/crpg FLATTEN played"),
        [json!(["Pillars", "2022-05-01"]), json!(["Pillars", "2022-06-01"])]
    );
    assert_eq!(rows("TABLE WITHOUT ID T.text FLATTEN file.tasks AS T WHERE T.completed").len(), 2);
}

#[test]
fn fields_are_found_however_they_are_written() {
    assert_eq!(value("next-line"), "Read more");
    assert_eq!(value("Next-Line"), "Read more");
    assert_eq!(rows("TABLE WITHOUT ID studio.founded, studio.file.name FROM #games/mobas"), [json!([2006.0, "Riot"])]);
    assert_eq!(
        rows("TABLE WITHOUT ID length.hours, started.year, started.month FROM #games/mobas"),
        [json!([7.0, 2021.0, 5.0])]
    );
    assert_eq!(value("nothing.at.all"), Json::Null);
    assert_eq!(value("[[LoL]].rating"), 7.0);
    assert_eq!(value("this.file.name"), "Dashboard");
    assert_eq!(value("row.file.folder"), "");
}

#[test]
fn a_file_s_own_fields() {
    let of = |f: &str| rows(&format!("TABLE WITHOUT ID file.{f} FROM #games/crpg")).remove(0)[0].clone();
    assert_eq!(of("name"), "Pillars");
    assert_eq!(of("folder"), "Games");
    assert_eq!(of("tags"), json!(["#games", "#games/crpg"]));
    assert_eq!(of("etags"), json!(["#games/crpg"]));
    assert_eq!(of("aliases"), json!(["PoE 2"]));
    assert_eq!(of("inlinks"), json!(["[[Dashboard]]"]));
    assert_eq!(of("outlinks"), json!(["[[LoL]]"]));
    assert_eq!(of("mday"), "2026-12-21");
    assert_eq!(rows("TABLE WITHOUT ID file.day FROM \"Journal\""), [json!(["2026-12-24"])]);
}

/// Each function with an example of the reference, or one as simple.
#[test]
fn functions_answer_as_documented() {
    for (e, is) in [
        ("round(16.555555, 2)", json!(16.56)),
        ("trunc(-93.333)", json!(-93.0)),
        ("min(1, 2, 3)", json!(1.0)),
        ("max([1, 5, 3])", json!(5.0)),
        ("sum([1, 2, 3])", json!(6.0)),
        ("sum([])", Json::Null),
        ("product([1,2,3])", json!(6.0)),
        ("average([1, 2, 3])", json!(2.0)),
        ("reduce([100, 20, 3], \"-\")", json!(77.0)),
        ("minby([1, 2, 3], (k) => 0 - k)", json!(3.0)),
        ("contains(\"Hello\", \"Lello\")", json!(false)),
        ("contains([\"#a/b\"], \"#a\")", json!(true)),
        ("econtains([\"These\", \"are\"], \"ese\")", json!(false)),
        ("icontains(\"HELLO\", \"hell\")", json!(true)),
        ("containsword(\"Hello there!\", \"hello\")", json!(true)),
        ("containsword([\"I have no words.\", \"words\"], \"Word\")", json!([false, false])),
        ("extract({ a: 1, b: 2 }, \"a\")", json!({"a": 1.0})),
        ("sort(list(3, 2, 1))", json!([1.0, 2.0, 3.0])),
        ("reverse(list(1, 2, 3))", json!([3.0, 2.0, 1.0])),
        ("length([1, 2, 3])", json!(3.0)),
        ("nonnull([1, null, 3])", json!([1.0, 3.0])),
        ("firstvalue([null, 1, 2])", json!(1.0)),
        ("all([true, false])", json!(false)),
        ("any(list(1, 2, 3), (x) => x > 2)", json!(true)),
        ("none([1, 2, 3], (x) => x = 0)", json!(true)),
        ("join(list(1, 2, 3), \" \")", json!("1 2 3")),
        ("filter([1, 2, 3], (x) => x >= 2)", json!([2.0, 3.0])),
        ("unique([1, 3, 7, 3, 1])", json!([1.0, 3.0, 7.0])),
        ("map([1, 2, 3], (x) => x + 2)", json!([3.0, 4.0, 5.0])),
        ("flat(list(1, list(21, list(311, 312))), 1)", json!([1.0, 21.0, [311.0, 312.0]])),
        ("slice([1, 2, 3, 4, 5], 0, 2)", json!([1.0, 2.0])),
        ("slice([1, 2, 3, 4, 5], -2)", json!([4.0, 5.0])),
        ("regextest(\"\\w+\", \"hello\")", json!(true)),
        ("regexmatch(\"what\", \"what's up dog?\")", json!(false)),
        ("regexreplace(\"Suite 1000\", \"\\d+\", \"-\")", json!("Suite -")),
        ("replace(\"The big dog\", \"big\", \"small\")", json!("The small dog")),
        ("lower(\"Test\")", json!("test")),
        ("split(\"hello world\", \" \")", json!(["hello", "world"])),
        ("startswith(\"yes\", \"ye\")", json!(true)),
        ("padleft(\"hello\", 7, \"!\")", json!("!!hello")),
        ("padright(\"yes\", 5)", json!("yes  ")),
        ("substring(\"hello\", 2, 4)", json!("ll")),
        ("truncate(\"Hello there!\", 8)", json!("Hello...")),
        ("truncate(\"Hello there!\", 8, \"/\")", json!("Hello t/")),
        ("default(null, 3)", json!(3.0)),
        ("default([1, null], 2)", json!([1.0, 2.0])),
        ("ldefault(null, 5)", json!(5.0)),
        ("choice(false, 1, 2)", json!(2.0)),
        ("striptime(date(2026-12-24T10:00))", json!("2026-12-24")),
        (
            "dateformat(date(2026-12-04T09:05), \"yyyy-MM-dd HH:mm 'at' cccc d/M\")",
            json!("2026-12-04 09:05 at Friday 4/12"),
        ),
        ("durationformat(dur(\"3 days 7 hours 43 seconds\"), \"ddd'd' hh'h' ss's'\")", json!("003d 07h 43s")),
        ("number(\"18 years\")", json!(18.0)),
        ("number(34)", json!(34.0)),
        ("number(\"hmm\")", Json::Null),
        ("string(18)", json!("18")),
        ("typeof([1, 2, 3])", json!("array")),
        ("typeof(date(today))", json!("date")),
        ("object(\"a\", 6)", json!({"a": 6.0})),
        ("meta([[2021-11-01#Next steps]]).subpath", json!("Next steps")),
        ("meta([[Some page#^bcf817]]).type", json!("block")),
        ("date(\"2025-01-02\")", json!("2025-01-02")),
        ("list(\"A\", \"B\", \"C\")[0]", json!("A")),
        ("{ a: 1, b: { c: 2 } }.b.c", json!(2.0)),
        ("hash(\"a\") = hash(\"a\")", json!(true)),
    ] {
        assert_eq!(value(e), is, "{e}");
    }
}

#[test]
fn dates_and_durations_are_reckoned_together() {
    for (e, is) in [
        ("date(today)", "2026-12-24"),
        ("date(tomorrow)", "2026-12-25"),
        ("date(sow)", "2026-12-21"),
        ("date(som)", "2026-12-01"),
        ("date(today) + dur(1 month)", "2027-01-24"),
        ("date(2026-01-31) + dur(1 month)", "2026-02-28"),
        ("date(today) - dur(1 w)", "2026-12-17"),
    ] {
        assert_eq!(value(e), is, "{e}");
    }
    assert_eq!(value("(date(2026-12-24) - date(2026-12-20)).days"), 4.0);
    assert_eq!(value("dur(1 s, 2 m, 3 h) = dur(1second 2min 3h)"), true);
    assert_eq!(value("null <= date(today)"), true, "as the documentation warns");
    assert_eq!(rows("LIST WHERE file.mday >= date(today)"), ["Journal/2026-12-24.md", "People/Riot.md"]);
}

#[test]
fn tasks_carry_their_fields_and_their_children() {
    let texts = |q: &str| -> Vec<String> {
        ask(q)["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["text"].as_str().unwrap().split(' ').next().unwrap().into())
            .collect()
    };
    assert_eq!(texts("TASK WHERE !completed"), ["tidy", "Bedroom", "halfway"]);
    assert_eq!(texts("TASK WHERE completed"), ["kitchen", "rest"]);
    assert_eq!(texts("TASK WHERE urgent"), ["Bedroom"]);
    assert_eq!(texts("TASK WHERE checked AND !completed"), ["halfway"]);
    assert_eq!(texts("TASK WHERE contains(tags, \"#home\")"), ["kitchen"]);
    assert_eq!(
        texts("TASK WHERE due < date(today)"),
        ["tidy", "kitchen", "Bedroom", "rest", "halfway"],
        "null is before"
    );
    assert_eq!(texts("TASK WHERE typeof(due) = \"date\" AND due < date(today)"), ["tidy"]);
    assert_eq!(texts("TASK WHERE completion = date(2026-12-01)"), ["rest"]);
    assert_eq!(texts("TASK WHERE type = \"day\""), ["halfway"], "a task has its page's fields");
    assert_eq!(
        rows(
            "TABLE WITHOUT ID length(file.tasks), length(filter(file.tasks, (t) => !t.fullyCompleted)) FROM \"Dashboard\""
        ),
        [json!([4.0, 2.0])]
    );
    // A parent found brings its children, whatever they are; a child alone shows alone.
    let Ok(Widget::Column { children }) = show("TASK FROM \"Dashboard\" WHERE !completed", &sight()) else { panic!() };
    let Some(Widget::Column { children }) = children.get(1) else { panic!("{children:?}") };
    assert!(matches!(children.as_slice(), [Widget::Task { children, .. }] if children.len() == 2), "{children:?}");
}

#[test]
fn what_a_block_shows() {
    let drawn = |q: &str| show(q, &sight()).unwrap();
    assert_eq!(
        drawn("LIST started FROM #games SORT started"),
        Widget::List {
            items: vec![
                Widget::markdown("[[Games/finished/Stardew|Stardew]]: 2021-04-04"),
                Widget::markdown("[[Games/LoL|LoL]]: 2021-05-16"),
                Widget::markdown("[[Games/Pillars|Pillars]]: 2022-04-21"),
            ]
        }
    );
    assert_eq!(
        drawn("LIST rows.file.link FROM #games GROUP BY type"),
        Widget::List {
            items: vec![Widget::markdown(
                "game\n- [[Games/LoL|LoL]]\n- [[Games/Pillars|Pillars]]\n- [[Games/finished/Stardew|Stardew]]"
            )]
        }
    );
    let Widget::Table { columns, rows } = drawn("TABLE rating AS \"Mark\", finished FROM #games") else { panic!() };
    assert_eq!(columns, ["File (3)", "Mark", "finished"]);
    assert_eq!(rows.first().and_then(|r| r.get(1)), Some(&Widget::text("7")));
    assert_eq!(rows.first().and_then(|r| r.get(2)), Some(&Widget::faint("-")));
    assert_eq!(drawn("LIST WHERE rating = 1000"), Widget::faint("Nothing found"));
    let Widget::Column { children } = drawn("CALENDAR file.mday") else { panic!() };
    let Some(Widget::Grid { cells, .. }) = children.get(1) else { panic!() };
    let dotted: Vec<&str> = cells.iter().filter(|c| c.dots > 0).map(|c| c.text.as_str()).collect();
    assert_eq!(dotted, ["20", "21", "22", "23", "24", "25"]);
    assert!(show("CALENDAR file.name", &sight()).unwrap_err().contains("found a string"));
}

#[test]
fn a_query_that_does_too_much_stops() {
    let start = std::time::Instant::now();
    let big = "list(1,2,3,4,5,6,7,8,9,10)";
    let nested = (0..12).fold("x".to_string(), |e, i| format!("map({big}, (v{i}) => {e})"));
    let e = answer(&format!("LIST {nested}"), &sight()).unwrap_err();
    assert!(e.contains("does too much"), "{e}");
    let e = answer("LIST (\"abcdefghij\" * 10000) * 10000", &sight()).unwrap_err();
    assert!(e.contains("too long"), "{e}");
    assert!(answer("LIST regextest(\"(a{1000}){1000}\", \"a\")", &sight()).is_err());
    // (Four seconds here; over a minute on the 32-bit ARM that GitHub emulates.)
    assert!(start.elapsed().as_secs() < 300, "{:?}", start.elapsed());
}

/// `` `= this.x` `` shows its answer in the line, and what is wrong with it.
#[test]
fn a_query_in_a_line_shows_its_answer() {
    use pyrite_extend::Module;
    let said = |line: &str| -> Vec<(String, String)> {
        let marks = super::Dataview.marks(line, &sight());
        marks.into_iter().filter_map(|m| Some((line.get(m.range)?.to_string(), m.text?))).collect()
    };
    let one = |code: &str, text: &str| vec![(code.to_string(), text.to_string())];
    assert_eq!(said("the file `= this.file.name`, here"), one("`= this.file.name`", "Dashboard"));
    assert_eq!(said("`= length(this.file.tasks) + 1`"), one("`= length(this.file.tasks) + 1`", "5"));
    assert_eq!(said("`= [[LoL]].studio`"), one("`= [[LoL]].studio`", "Riot"));
    assert_eq!(said("`= date(today) + dur(1 day)` and `code`").len(), 1);
    assert!(said("`= (`").first().is_some_and(|(_, t)| t.starts_with('(')));
}

proptest::proptest! {
    /// Whatever is asked, an answer or a message.
    #[test]
    fn no_query_brings_the_module_down(
        q in "(LIST|TABLE|TASK|CALENDAR) (length|slice|round|date|map|file\\.tasks|rating|this|[a-z]|[0-9]|\\(|\\)|\\[|\\]|\\.|,|-|\\*|/|%|<|=| => | WHERE | SORT | GROUP BY | FLATTEN | LIMIT |\"é\"){0,14}"
    ) {
        let _ = show(&q, &sight());
    }
}
