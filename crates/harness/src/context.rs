//! What a model is told of a long conversation. A model holds so many tokens and no more: past
//! that, a server refuses, or cuts the beginning without a word. So the older part is summed up
//! before ([`Record::Compacted`]), and the model is told the summary and what followed. The records
//! keep everything: the person still reads it all, and nothing is lost if the summary is poor.
//!
//! Sizes are the server's count of tokens where it gives one. What came since is estimated from its
//! bytes, on the large side: summing up a little early costs less than a beginning lost.

use std::borrow::Cow;

use crate::{Decision, Outcome, Record};

/// Bytes in a token, at the least: some four letters in English, three in most languages, three for
/// one Chinese or Japanese character.
const BYTES_PER_TOKEN: u64 = 3;

/// Characters of one thing said, in a transcript: the longest first, then shorter ones until the
/// whole fits.
const LENGTHS: [usize; 4] = [4_000, 1_000, 300, 100];

/// What `text` weighs, in tokens, more or less.
pub(crate) fn tokens(text: &str) -> u64 {
    (text.len() as u64).div_ceil(BYTES_PER_TOKEN)
}

/// What these records weigh when a model is told them.
pub(crate) fn weight<'a>(records: impl IntoIterator<Item = &'a Record>) -> u64 {
    records.into_iter().map(weight_of).fold(0, u64::saturating_add)
}

fn weight_of(record: &Record) -> u64 {
    match record {
        Record::User(text) | Record::Command { prompt: text, .. } | Record::Assistant(text) => tokens(text),
        Record::Compacted { summary, .. } => tokens(summary),
        Record::Called(call) => tokens(&call.parameters.to_string()).saturating_add(tokens(&call.tool)),
        Record::Returned(returned) => tokens(returned.outcome.for_model()),
        Record::PutBack(_) | Record::Decided { .. } => tokens("one line of the application's"),
        // Never told.
        Record::Thought(_) | Record::Failed(_) | Record::Spent(_) => 0,
    }
}

/// Where the last summary is, and where what is still told whole after it begins.
fn last_summary(records: &[Record]) -> Option<(usize, usize)> {
    records.iter().enumerate().rev().find_map(|(at, r)| match r {
        Record::Compacted { tail, .. } => Some((at, at.saturating_sub(*tail))),
        _ => None,
    })
}

/// The records a model is told, those from `from` on left out: all of them, or the last summary
/// and what it didn't sum up.
fn told_before(records: &[Record], end: usize) -> impl Iterator<Item = &Record> {
    let (summary, start) = match last_summary(records) {
        Some((at, start)) => (records.get(at), start),
        None => (None, 0),
    };
    let rest = records.iter().take(end).skip(start).filter(|r| !matches!(r, Record::Compacted { .. }));
    summary.into_iter().chain(rest)
}

/// What a model is told of a conversation: all of it, or its last summary, then what followed.
pub(crate) fn told(records: &[Record]) -> Cow<'_, [Record]> {
    if last_summary(records).is_none() {
        return Cow::Borrowed(records);
    }
    Cow::Owned(told_before(records, records.len()).cloned().collect())
}

/// Where the part still told whole begins if the conversation is summed up now: at the person's last
/// message, or at an earlier one while what follows weighs `room` tokens at most. `None`: there is
/// nothing before it to sum up.
pub(crate) fn cut(records: &[Record], room: u64) -> Option<usize> {
    let start = last_summary(records).map_or(0, |(_, start)| start);
    let mut at = None;
    let mut kept = 0u64;
    for (i, record) in records.iter().enumerate().skip(start).rev() {
        kept = kept.saturating_add(weight_of(record));
        if at.is_some() && kept > room {
            break;
        }
        if matches!(record, Record::User(_) | Record::Command { .. }) {
            at = Some(i);
        }
    }
    at.filter(|at| something_said(told_before(records, *at)))
}

/// Whether there is anything to sum up in these records, their former summary aside.
fn something_said<'a>(mut records: impl Iterator<Item = &'a Record>) -> bool {
    records.any(|r| weight_of(r) > 0 && !matches!(r, Record::Compacted { .. }))
}

/// Whether anything was said since the last summary (or at all, without one).
pub(crate) fn something_said_since(records: &[Record]) -> bool {
    something_said(told_before(records, records.len()))
}

/// The older part of a conversation, for the model that sums it up: what comes before `end`, in at
/// most `room` characters.
pub(crate) fn older(records: &[Record], end: usize, room: usize) -> String {
    write(&told_before(records, end).collect::<Vec<_>>(), room)
}

/// A conversation as a text a model can read, in at most `room` characters: who said what, the
/// tools used and what they gave, each cut short when the whole is too long, then the middle left
/// out. What the model thought isn't in it.
pub fn transcript(records: &[Record], room: usize) -> String {
    write(&records.iter().collect::<Vec<_>>(), room)
}

fn write(records: &[&Record], room: usize) -> String {
    let mut text = String::new();
    for length in LENGTHS {
        text = records.iter().filter_map(|r| line(r, records, length)).collect::<Vec<_>>().join("\n\n");
        if text.chars().count() <= room {
            return text;
        }
    }
    // Its beginning says what the person wanted; its end, where things are.
    let half = room / 2;
    let count = text.chars().count();
    let head: String = text.chars().take(half).collect();
    let tail: String = text.chars().skip(count.saturating_sub(half)).collect();
    format!("{head}\n\n[…]\n\n{tail}")
}

/// One record of a transcript, each text in it cut at `length` characters.
fn line(record: &Record, all: &[&Record], length: usize) -> Option<String> {
    let short = |text: &str| match text.trim().char_indices().nth(length) {
        Some((end, _)) => format!("{}…", text.trim().get(..end).unwrap_or_default()),
        None => text.trim().to_string(),
    };
    let tool = |id: &str| {
        let call = all.iter().find_map(|r| match r {
            Record::Called(call) if call.id == *id => Some(call),
            _ => None,
        });
        call.map_or_else(|| "a tool".to_string(), |c| format!("{} {}", c.tool, short(&c.parameters.to_string())))
    };
    match record {
        Record::User(text) | Record::Command { typed: text, .. } => Some(format!("PERSON: {}", short(text))),
        Record::Assistant(text) if text.trim().is_empty() => None,
        Record::Assistant(text) => Some(format!("ASSISTANT: {}", short(text))),
        Record::Compacted { summary, .. } => Some(format!("(What came before, summed up:)\n{}", short(summary))),
        Record::Returned(returned) => {
            let gave = match &returned.outcome {
                Outcome::Done(text) => short(text),
                Outcome::Failed(text) => format!("failed: {}", short(text)),
                Outcome::Refused => "refused by the person".to_string(),
                Outcome::Proposed => "proposed to the person".to_string(),
                Outcome::Cancelled => "cancelled".to_string(),
            };
            Some(format!("(tool {} → {gave})", tool(&returned.id)))
        }
        Record::PutBack(id) => Some(format!("(The person put back what this changed: {})", tool(id))),
        Record::Decided { id, decision } => Some(match decision {
            Decision::Accepted { .. } => format!("(The person accepted: {})", tool(id)),
            Decision::Refused(None) => format!("(The person refused: {})", tool(id)),
            Decision::Refused(Some(why)) => format!("(The person refused: {}, saying: {})", tool(id), short(why)),
        }),
        Record::Called(_) | Record::Thought(_) | Record::Failed(_) | Record::Spent(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Call, Returned};

    fn said(n: usize) -> Vec<Record> {
        (1..=n)
            .flat_map(|i| [Record::User(format!("question {i}")), Record::Assistant(format!("answer {i}"))])
            .collect()
    }

    fn compacted(summary: &str, tail: usize) -> Record {
        Record::Compacted { summary: summary.into(), tail }
    }

    /// Told: the last summary, what it left out of it, and what came since; twice over too.
    #[test]
    fn a_model_is_told_the_summary_and_what_followed() {
        let mut records = said(3);
        assert_eq!(told(&records), records.as_slice(), "all of it, when nothing was summed up");
        records.push(compacted("one", 2));
        records.push(Record::User("question 4".into()));
        let four = [compacted("one", 2), records[4].clone(), records[5].clone(), records[7].clone()];
        assert_eq!(told(&records), four.as_slice());
        // The new part overlaps the old one's: the summary goes nowhere twice.
        records.push(compacted("two", 3));
        assert_eq!(told(&records).as_ref(), [compacted("two", 3), records[5].clone(), records[7].clone()]);
    }

    /// Cut at a message of the person's, never between a call and its result.
    #[test]
    fn it_is_cut_at_the_persons_messages() {
        let mut records = said(2);
        let call = Call { id: "1".into(), tool: "read".into(), parameters: json!({}) };
        records.push(Record::User("question 3".into()));
        records.push(Record::Called(call));
        records.push(Record::Returned(Returned::new("1", Outcome::Done("x".repeat(300)))));
        assert_eq!(cut(&records, 0), Some(4), "the last one, whatever it weighs");
        assert_eq!(cut(&records, 110), Some(4));
        assert_eq!(cut(&records, 120), Some(2), "and the one before when there is room");
        assert_eq!(cut(&records, 10_000), None, "nothing is left to sum up");
        assert_eq!(cut(&said(1), 0), None);
        records.push(compacted("so far", 3));
        assert_eq!(cut(&records, 0), None, "nothing new before the last message");
    }

    #[test]
    fn a_transcript_fits_in_its_room() {
        let call = Call { id: "1".into(), tool: "read_note".into(), parameters: json!({"path": "A.md"}) };
        let records = vec![
            Record::User("Read A".into()),
            Record::Thought("hm".into()),
            Record::Called(call),
            Record::Returned(Returned::new("1", Outcome::Done("long ".repeat(400)))),
            Record::Assistant("Done.".into()),
            Record::Decided { id: "1".into(), decision: Decision::Refused(Some("no".into())) },
        ];
        let whole = transcript(&records, 100_000);
        assert!(whole.starts_with("PERSON: Read A\n\n(tool read_note {\"path\":\"A.md\"} → long long"), "{whole}");
        assert!(whole.ends_with("ASSISTANT: Done.\n\n(The person refused: read_note {\"path\":\"A.md\"}, saying: no)"));
        for room in [600, 200, 50, 1, 0] {
            let cut = transcript(&records, room);
            assert!(cut.chars().count() <= room + 7, "{room}: {}", cut.chars().count());
        }
    }
}
