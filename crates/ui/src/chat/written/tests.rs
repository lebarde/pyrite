use std::collections::BTreeSet;
use std::time::Duration;

use pyrite_harness::{Call, Failure, Outcome, Record, Returned, Spent};
use serde_json::json;

use super::*;

fn call(id: &str, tool: &str, parameters: Value) -> Record {
    Record::Called(Call { id: id.into(), tool: tool.into(), parameters })
}

fn returned(id: &str, outcome: Outcome) -> Record {
    Record::Returned(Returned::new(id, outcome))
}

fn fold(fold: Fold, open: bool, failed: bool) -> Kind {
    Kind::Fold { fold, open, failed }
}

/// What a conversation is made of: a question, steps, an answer, a failure, what it cost.
fn conversation() -> Vec<Record> {
    let found = json!({"count": 1, "truncated": false,
        "results": [{"path": "Choir/Spring.md", "lines": ["The *concert*", "again"]}]});
    vec![
        Record::User("When?\nWhere?".into()),
        Record::Thought("Look in the notes.".into()),
        call("1", "search", json!({"query": "*concert*"})),
        returned("1", Outcome::Done(found.to_string())),
        call("2", "read_note", json!({"path": "a]]b.md"})),
        returned("2", Outcome::Failed("no note".into())),
        call("3", "other", json!(null)),
        returned("3", Outcome::Cancelled),
        Record::Assistant("In May.\n```rust\nlet a = vec![1];".into()),
        Record::Failed(Failure::Model("no\nanswer".into())),
        Record::Spent(Spent { model: "m".into(), calls: 2, ..Spent::default() }),
    ]
}

/// The steps fold into a line that sums them up; what was said is Markdown around them.
#[test]
fn the_conversation_is_written_as_a_note() {
    let Written { text, drawn, waiting } = written(&conversation(), &BTreeSet::new(), false);
    let expected = "> When?\n> Where?\n\n\u{a0}\n\n\
        In May.\n```rust\nlet a = vec![1];\n```\n\n\
        > [!failure] The model gave no answer: `no answer`\n\n\u{a0}\n\n";
    assert_eq!(text, expected);
    let summary = "Thought, searched for “*concert*”, read a]]b, called other";
    let lines: Vec<(usize, &str)> = drawn.iter().map(|d| (d.line, d.text.as_str())).collect();
    assert_eq!(lines, [(3, summary), (12, "m · 0 s")]);
    assert_eq!(drawn.first().map(|d| &d.kind), Some(&fold(Fold::Steps(1), false, false)));
    assert_eq!(waiting, None);
}

/// Unfolded, the steps show each on a line; under those unfolded, what they hold, in a quote.
#[test]
fn the_steps_unfold_and_each_of_them() {
    let open = BTreeSet::from([Fold::Steps(1), Fold::Step(2), Fold::Step(4), Fold::Step(6)]);
    let Written { text, drawn, .. } = written(&conversation(), &open, false);
    let expected = "> When?\n> Where?\n\n\u{a0}\n\u{a0}\n\
        \u{a0}\n> [[Choir/Spring]] — The *concert* (+1)\n\n\
        \u{a0}\n> *The tool failed:*\n> no note\n\n\
        \u{a0}\n> *Cancelled before it ran*\n\n\
        In May.\n";
    assert!(text.starts_with(expected), "{text}");
    let kinds: Vec<(usize, &Kind, &str)> = drawn.iter().take(5).map(|d| (d.line, &d.kind, d.text.as_str())).collect();
    assert_eq!(
        kinds,
        [
            (3, &fold(Fold::Steps(1), true, false), "Thought, searched for “*concert*”, read a]]b, called other"),
            (4, &fold(Fold::Step(1), false, false), "Reasoning — Look in the notes."),
            (5, &fold(Fold::Step(2), true, false), "Searches for “*concert*”"),
            (8, &fold(Fold::Step(4), true, true), "Reads a]]b"),
            (12, &fold(Fold::Step(6), true, true), "other"),
        ]
    );

    // What the model thinks, shown as it is.
    let thought = written(&conversation(), &BTreeSet::from([Fold::Steps(1), Fold::Step(1)]), false).text;
    assert!(thought.contains("\u{a0}\n\u{a0}\n> Look in the notes.\n\n\u{a0}\n"), "{thought}");
}

/// Under way: the model thinks where it will speak; a line is kept there for it.
#[test]
fn a_turn_under_way_keeps_a_line_where_the_model_will_speak() {
    let records = conversation();
    let thinking = written(records.get(..2).unwrap(), &BTreeSet::from([Fold::Steps(1)]), true);
    assert_eq!(thinking.text, "> When?\n> Where?\n\n\u{a0}\n\u{a0}\n\n\u{a0}\n");
    assert_eq!(thinking.drawn.get(1).map(|d| d.text.as_str()), Some("Thinking…"));
    assert_eq!(thinking.waiting, Some(6));
}

/// The kinds of step, each said once, in the order the model took them; counted when more than
/// one.
#[test]
fn the_steps_are_summed_up() {
    let read = |path: &str| call("r", "read_note", json!({"path": path}));
    let search = |query: &str| call("s", "search", json!({"query": query}));
    let records = [
        search("concert"),
        read("Choir/Spring.md"),
        Record::Thought(String::new()),
        search("rehearsal\nday"),
        read("Choir/Spring.md"),
        call("o", "open_note", json!({})),
        call("l", "list_notes", json!({})),
        read("Choir/Autumn.md"),
        call("x", "weather", json!({})),
        call("y", "maps", json!({})),
        call("z", "weather", json!({})),
    ];
    assert_eq!(
        summary(records.iter(), &records),
        "Searched 2 times, read 2 notes, thought, read the open note, listed the notes, called weather, maps"
    );
    assert_eq!(summary(records.iter().take(2), &records), "Searched for “concert”, read Spring");
    let long = call("s", "search", json!({"query": "word ".repeat(20)}));
    assert_eq!(summary([long].iter(), &[]), format!("Searched for “{}…”", "word ".repeat(8).trim_end()));

    // The person is asked: nothing is deleted yet.
    let mut asked = vec![call("d", "delete_note", json!({"path": "Dune.md"}))];
    assert_eq!(summary(asked.iter(), &asked), "Proposed changes to Dune");
    asked.push(returned("d", Outcome::Done(String::new())));
    assert_eq!(summary(asked.iter(), &asked), "Deleted Dune");
}

/// What a tool gave back reads as fits it, never as raw JSON.
#[test]
fn a_calls_result_is_laid_out_to_be_read() {
    let listed = result("list_notes", "Choir/Spring.md\na]]b.md\n[cut at 3 characters]");
    assert_eq!(listed, ["[[Choir/Spring]]", "a\\]\\]b", "*\\[cut at 3 characters\\]*"]);

    let found = json!({"results": [
        {"path": "Choir/Spring.md", "lines": ["The *concert*"], "more": 4},
        {"path": "Old.md", "lines": []},
    ]});
    assert_eq!(result("search", &found.to_string()), ["[[Choir/Spring]] — The *concert* (+4)", "[[Old]]"]);
    assert_eq!(result("search", r#"{"results": []}"#), ["*No results*"]);

    let open = json!({"path": "Choir/Spring.md", "selected": "May", "text": "# Spring\nIn May."});
    let open = result("open_note", &open.to_string());
    assert_eq!(open, ["[[Choir/Spring]]", "*Selected text:*", "May", "", "# Spring", "In May."]);

    // A note's text as it reads in the note; what it embeds, as a link.
    assert_eq!(result("read_note", "# Spring\n![[Choir.png]]\n[!note]"), ["# Spring", "[[Choir.png]]", "\\[!note]"]);
    // Another tool's JSON as its fields; a list of plain values on a line.
    let other = json!({"count": 1, "days": [{"at": 1}], "place": {"city": "Lyon", "tags": ["a", "b"]}});
    assert_eq!(
        result("other", &other.to_string()),
        ["*count:* 1", "*days.1.at:* 1", "*place.city:* Lyon", "*place.tags:* a, b"]
    );
    // JSON cut short, as text.
    assert_eq!(result("search", "{\"results\": [\n[cut"), [r#"{"results": \["#, r"\[cut"]);
}

/// What the model gave a tool shows when the title doesn't say it.
#[test]
fn a_calls_parameters_show_when_its_title_doesnt_say_them() {
    let search = Call { id: "1".into(), tool: "search".into(), parameters: json!({"query": "x"}) };
    assert_eq!(call_body(&search, Some(&Outcome::Refused)), ["*Not allowed*"]);
    let other = Call { id: "2".into(), tool: "other".into(), parameters: json!({"n": 2, "text": "two\nlines"}) };
    assert_eq!(call_body(&other, None), ["*n:* 2", "*text:* two", "lines"]);
    assert_eq!(fields(&json!({}), ""), Vec::<String>::new());
}

#[test]
fn what_a_turn_cost_is_said_on_a_line_and_in_full() {
    let spent = Spent {
        model: "gemma4:12b".into(),
        calls: 3,
        read: Some(5820),
        written: Some(312),
        waited: Duration::from_millis(8000),
        wrote: Duration::from_millis(6200),
        held: None,
    };
    let (line, more) = said_of_spent(&spent);
    assert_eq!(line, "gemma4:12b · 14 s · 5820 → 312 tokens · 50 tokens/s");
    assert_eq!(more, "3 calls to the model\nBefore the first word: 8 s\nWriting: 6 s");
    // Tokens the server didn't count, and a model too quick to time, are left out.
    let quick = Spent { read: None, wrote: Duration::from_millis(100), ..spent.clone() };
    assert_eq!(said_of_spent(&quick).0, "gemma4:12b · 8 s");
    let quick = Spent { wrote: Duration::from_millis(100), ..spent };
    assert_eq!(said_of_spent(&quick).0, "gemma4:12b · 8 s · 5820 → 312 tokens");
    assert_eq!(duration(Duration::from_secs(139)), "2 min 19 s");
}

/// Only the signs that would mean something are escaped: Pyrite shows the backslash.
#[test]
fn a_text_shows_each_of_its_signs() {
    assert_eq!(escaped("At 8.30, room 2: *all*"), r"At 8.30, room 2: \*all\*");
    assert_eq!(escaped("  - a [link] #tag"), r"\- a \[link\] \#tag");
    assert_eq!(escaped("12. b"), r"12\. b");
    assert_eq!(escaped("12 b. c"), "12 b. c");
}

#[test]
fn a_servers_error_says_what_is_wrong() {
    let busy = r#"ProviderResponseError: status 503: {"error":{"code":"closed","message":"no `card` is free"}}"#;
    assert_eq!(verbatim(&reason(busy)), "`no 'card' is free`");
    assert_eq!(reason(r#"status 400: {"message": "wrong model"}"#), "wrong model");
    for whole in ["connection refused", "status 500: {not json", "{}", ""] {
        assert_eq!(reason(whole), whole);
    }
}
