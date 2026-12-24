//! Tags renamed and merged over the whole vault, as the Tag Wrangler plugin does: in the text and in
//! the properties, the tags inside it too (`#a` to `#b` makes `#b/c` of `#a/c`). Nothing in code is
//! touched, and each note changed keeps its former text in its history.

use std::ops::Range;

use pyrite_extend::{
    About, Changes, Command, Contributes, Host, Menu, Module, Param, ParamKind, Refused, code_spans, first_line,
};
use pyrite_i18n::{fill, tr, trn};
use pyrite_model::line::{fence_closes, fence_open};
use serde_json::{Value as Json, json};

use crate::shared::text_param;

/// The module.
pub struct Tags;

impl Module for Tags {
    fn about(&self) -> About {
        About {
            id: "tag-tools".into(),
            name: "Tag tools".into(),
            description: "Tags renamed and merged in all the notes at once".into(),
            on: false,
        }
    }

    fn contributes(&self) -> Contributes {
        let text = |name: &str, description: &str| Param {
            name: name.into(),
            description: description.into(),
            required: true,
            ..Param::default()
        };
        Contributes {
            commands: vec![Command {
                name: "rename".into(),
                label: "Rename the tag".into(),
                description: "in every note, with the tags inside it; one that is there already needs `merge`".into(),
                icon: "hash".into(),
                params: vec![
                    text("tag", "The tag, with or without its #."),
                    text("name", "Its new one."),
                    Param {
                        name: "merge".into(),
                        description: "Make them one, if there is a tag of that name.".into(),
                        kind: ParamKind::Bool,
                        required: false,
                    },
                ],
                changes: Changes::Files,
                menus: vec![Menu::Tag],
                ..Command::default()
            }],
            ..Contributes::default()
        }
    }

    fn run(&self, _: &str, params: &Json, host: &mut dyn Host) -> Result<Json, Refused> {
        let (from, to) = (tag(text_param(params, "tag"))?, tag(text_param(params, "name"))?);
        if from == to {
            return Err(Refused::new("the tag is called so already"));
        }
        let sight = host.sight();
        let has = |tags: &[String], t: &str| tags.iter().any(|x| is_in(x, t));
        let notes = sight.vault.notes();
        let merges = !from.eq_ignore_ascii_case(&to)
            && notes.iter().any(|n| n.tags.iter().any(|x| x.to_lowercase() == to.to_lowercase()));
        if merges && params.get("merge").and_then(Json::as_bool) != Some(true) {
            let why = tr("There is a tag #{tag} already: tick Merge to make them one. That can't be told apart again.");
            return Err(Refused(fill(why, &[("tag", &to)])));
        }
        let with: Vec<&str> = notes.iter().filter(|n| has(&n.tags, &from)).map(|n| &*n.path).collect();
        if with.is_empty() {
            return Err(Refused(format!("no note has the tag #{from}")));
        }
        let (mut changed, mut failed) = (0usize, Vec::new());
        for path in with {
            let done = host.read(path).and_then(|text| match renamed(&text, &from, &to) {
                Some(new) => host.call("note.write", json!({"path": path, "text": new})).map(|_| 1),
                None => Ok(0),
            });
            match done {
                Ok(n) => changed += n,
                Err(e) => failed.push(format!("{path}: {e}")),
            }
        }
        let notes = fill(trn("{n} note", "{n} notes", changed as u64), &[("n", &changed)]);
        host.say(&format!("#{to} · {notes}"));
        Ok(json!({"notes": changed, "failed": failed}))
    }
}

/// A tag as a parameter gives it, without its `#`.
fn tag(text: &str) -> Result<String, Refused> {
    let t = text.trim().trim_start_matches('#').trim_matches('/');
    let fits = !t.is_empty() && t.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'));
    // All digits, it would be a number, not a tag.
    if fits && !t.chars().all(|c| c.is_ascii_digit()) && !t.contains("//") {
        Ok(t.to_string())
    } else {
        Err(Refused(format!(
            "`{}` can't be a tag: letters, digits, - _ and / only",
            t.chars().take(60).collect::<String>()
        )))
    }
}

/// Whether `t` is `tag` or inside it, whatever the case.
fn is_in(t: &str, tag: &str) -> bool {
    let (t, tag) = (t.to_lowercase(), tag.to_lowercase());
    t == tag || t.strip_prefix(&tag).is_some_and(|r| r.starts_with('/'))
}

/// `t` with the tag it is, or is inside, called `to`.
fn moved(t: &str, from: &str, to: &str) -> Option<String> {
    if !is_in(t, from) {
        return None;
    }
    // As many characters as `from` has: the case may change their bytes.
    let rest: String = t.chars().skip(from.chars().count()).collect();
    Some(format!("{to}{rest}"))
}

/// A note's text with the tag renamed; `None`: it isn't there.
fn renamed(text: &str, from: &str, to: &str) -> Option<String> {
    let front = first_line(text);
    let mut out = String::with_capacity(text.len());
    let (mut changed, mut fence, mut in_tags) = (false, None, false);
    for (n, raw) in text.split_inclusive('\n').enumerate() {
        let line = raw.trim_end_matches(['\n', '\r']);
        let end = raw.get(line.len()..).unwrap_or("");
        let edits = if n < front {
            property(line, &mut in_tags)
        } else {
            match fence {
                Some(open) => {
                    if fence_closes(line, open) {
                        fence = None;
                    }
                    Vec::new()
                }
                None => {
                    fence = fence_open(line);
                    if fence.is_some() { Vec::new() } else { inline(line) }
                }
            }
        };
        let mut at = 0usize;
        for r in edits {
            let Some(new) = line.get(r.clone()).and_then(|t| moved(t, from, to)) else { continue };
            out.push_str(line.get(at..r.start).unwrap_or(""));
            out.push_str(&new);
            at = r.end;
            changed = true;
        }
        out.push_str(line.get(at..).unwrap_or(""));
        out.push_str(end);
    }
    changed.then_some(out)
}

fn in_tag(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/')
}

/// The tags of a line of text, without their `#`: after a space or at the start, not in code.
fn inline(line: &str) -> Vec<Range<usize>> {
    let code = code_spans(line);
    let mut out = Vec::new();
    for (at, _) in line.match_indices('#') {
        let before = line.get(..at).and_then(|b| b.chars().last());
        let apart =
            before.is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '[' | '"' | '\'' | ',' | '*' | '_' | '>'));
        let start = at + 1;
        let len = line.get(start..).map_or(0, |r| r.find(|c: char| !in_tag(c)).unwrap_or(r.len()));
        if apart && len > 0 && !code.iter().any(|r| r.contains(&at)) {
            out.push(start..start + len);
        }
    }
    out
}

/// The tags a line of the properties gives: `tags: [a, b]`, `tags: a b`, or an item under `tags:`.
fn property(line: &str, in_tags: &mut bool) -> Vec<Range<usize>> {
    let item = line.trim_start().starts_with("- ") || line.trim() == "-";
    let start = if let Some((key, _)) = line.split_once(':').filter(|(k, _)| !k.starts_with([' ', '\t', '-', '#'])) {
        *in_tags = matches!(key.trim(), "tags" | "tag");
        key.len() + 1
    } else if item && *in_tags {
        line.find("- ").map_or(line.len(), |i| i + 2)
    } else {
        return Vec::new();
    };
    if !*in_tags {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    for (i, c) in line.char_indices().filter(|(i, _)| *i >= start).chain(std::iter::once((line.len(), ' '))) {
        match (in_tag(c), open) {
            (true, None) => open = Some(i),
            (false, Some(from)) => {
                out.push(from..i);
                open = None;
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_is_renamed_where_it_is_one() {
        let text = "---\ntags: [work, \"home/garden\", homework]\ntag: home\naliases: home\n---\r\n#home, (#Home/garden) `#home` x#home #homework\n```\n#home\n```\n## home #home\n";
        assert_eq!(
            renamed(text, "home", "house").unwrap(),
            "---\ntags: [work, \"house/garden\", homework]\ntag: house\naliases: home\n---\r\n#house, (#house/garden) `#home` x#home #homework\n```\n#home\n```\n## home #house\n"
        );
        assert_eq!(
            renamed("---\ntags:\n  - a\n  - b/a\nother:\n  - a\n---\n", "a", "é").unwrap(),
            "---\ntags:\n  - é\n  - b/a\nother:\n  - a\n---\n"
        );
        assert_eq!(renamed("nothing here", "a", "b"), None);
    }

    #[test]
    fn names_that_aren_t_tags_are_refused() {
        for bad in ["", "#", "a b", "2026", "a//b", "a,b", "a\nb"] {
            assert!(tag(bad).is_err(), "{bad}");
        }
        assert_eq!(tag("#a/b-c_é").unwrap(), "a/b-c_é");
    }
}
