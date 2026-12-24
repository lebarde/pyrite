//! What a vault tells the assistant, and the chat's `/` commands.
//!
//! The note [`AGENTS`] at the vault's root is the person's own word to the assistant: the one
//! text of the vault it follows, read again before each message. A line of it that starts with
//! `/name` **defines** a command, up to the next blank line; the same thing at the start of a
//! message **calls** it: its prompt is sent, `$ARGUMENTS` replaced by what follows the name.
//!
//! ```text
//! /sum-up Sum up the open note in five points. $ARGUMENTS
//! Write in French, without titles.
//! ```
//!
//! A long prompt goes in a file of its own, `commands/NAME.md` in the vault's settings folder,
//! or `.claude/commands/NAME.md`, which Claude Code reads too. A few names are Pyrite's
//! ([`BUILT_IN`]): they drive the chat itself.

use std::path::Path;

use pyrite_model::{Document, PropValue, line};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{Session, io};

/// The vault's instructions: the name other tools read too, at the vault's root.
pub const AGENTS: &str = "AGENTS.md";
/// Claude Code's folder of commands, in a vault.
const CLAUDE_COMMANDS: &str = ".claude/commands";
/// Bytes of a file of instructions.
const MAX_BYTES: usize = 256 * 1024;
/// Characters of instructions a model is given: they go with every message.
const MAX_TOLD: usize = 32_000;
/// Commands a vault defines, and the files read in a folder of them.
const MAX_COMMANDS: usize = 200;
/// Characters of a command's name.
const MAX_NAME: usize = 40;

/// The names Pyrite keeps for itself: the command each one runs, and the parameter what follows
/// the name goes in. The first ones show when nothing more than the `/` is typed.
pub const BUILT_IN: [(&str, &str, Option<&str>); 10] = [
    ("new", "chat.new", None),
    ("model", "chat.setModel", Some("model")),
    ("mode", "chat.setMode", Some("mode")),
    ("history", "chat.history", None),
    ("compact", "chat.compact", Some("focus")),
    ("export", "chat.makeNote", Some("name")),
    ("dream", "chat.dream", Some("focus")),
    ("review", "chat.review", None),
    ("memory", "chat.memory", None),
    ("stop", "chat.stop", None),
];

/// A command the vault defines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Defined {
    /// What comes after the `/`.
    pub name: String,
    /// What it is for, shown in the list.
    pub description: String,
    /// What the assistant is told when it is called.
    pub prompt: String,
    /// The file that defines it, from the vault's root.
    pub from: String,
}

/// What a vault tells the assistant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Instructions {
    /// [`AGENTS`]'s text without the commands it defines; empty when it says nothing.
    pub told: String,
    /// The first of each name.
    pub commands: Vec<Defined>,
}

/// What a line typed in the chat is.
#[derive(Clone, Debug, PartialEq)]
pub enum Typed {
    /// A message.
    Text,
    /// Run this command of Pyrite's, with these parameters.
    Run(&'static str, Value),
    /// Say this prompt.
    Say(String),
}

/// A command offered for what is typed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offered {
    /// What comes after the `/`.
    pub name: String,
    /// What it does: a built-in one's label (to translate), a defined one's first line.
    pub description: String,
    /// The command it runs, or the file that defines it.
    pub from: String,
    /// It is one of Pyrite's.
    pub built_in: bool,
    /// It waits for something after its name.
    pub argument: bool,
    /// The file whose command of the same name it hides.
    pub hides: Option<String>,
}

/// The name `text` starts with after a `/`, and what follows it.
fn named(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let (name, after) = rest.split_at_checked(end)?;
    right_name(name).then_some((name, after))
}

fn right_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_NAME
        && name.chars().all(|c| c.is_alphanumeric() || "-_".contains(c))
}

/// The commands `text` defines, and the text without them.
pub fn read(text: &str, from: &str) -> Instructions {
    let lines: Vec<&str> = text.lines().collect();
    let mut code = vec![false; lines.len()];
    for fence in line::fences(lines.iter().copied()) {
        code.iter_mut().take(fence.lines.end).skip(fence.lines.start).for_each(|c| *c = true);
    }
    let mut out = Instructions::default();
    let mut told: Vec<&str> = Vec::new();
    let mut rest = lines.iter().zip(&code).peekable();
    while let Some((line, code)) = rest.next() {
        let Some((name, first)) = named(line).filter(|_| !code) else {
            told.push(line);
            continue;
        };
        let mut prompt = vec![first.trim()];
        while let Some((line, _)) = rest.next_if(|(line, _)| !line.trim().is_empty()) {
            prompt.push(line.trim_end());
        }
        let prompt = prompt.join("\n").trim().to_string();
        define(&mut out.commands, name, "", prompt, from);
    }
    // Only the blank lines around it: an indent is the text's own.
    out.told = told.join("\n").trim_end().trim_start_matches('\n').to_string();
    out
}

/// Add a command, unless it says nothing or its name is taken.
fn define(commands: &mut Vec<Defined>, name: &str, description: &str, prompt: String, from: &str) {
    if prompt.is_empty() || commands.len() >= MAX_COMMANDS || commands.iter().any(|c| c.name == name) {
        return;
    }
    let first = if description.is_empty() { prompt.lines().next().unwrap_or_default() } else { description };
    let description = first.trim_start_matches('#').trim().replace("$ARGUMENTS", "…");
    commands.push(Defined { name: name.to_string(), description, prompt, from: from.to_string() });
}

/// `prompt` with what was typed after the name: in place of `$ARGUMENTS`, its words in place of
/// `$1` to `$9`; after the prompt when it has no place for it.
pub fn filled(prompt: &str, arguments: &str) -> String {
    let arguments = arguments.trim();
    let words: Vec<&str> = arguments.split_whitespace().collect();
    let mut out = String::new();
    let mut placed = false;
    let mut rest = prompt;
    // Once through the prompt: what was typed is never read for places of its own.
    while let Some((before, after)) = rest.split_once('$') {
        out.push_str(before);
        let digit = after.chars().next().and_then(|c| c.to_digit(10)).filter(|d| *d > 0);
        rest = if let Some(after) = after.strip_prefix("ARGUMENTS") {
            out.push_str(arguments);
            placed = true;
            after
        } else if let Some(n) = digit {
            out.push_str(words.get((n as usize).saturating_sub(1)).copied().unwrap_or_default());
            placed = true;
            after.get(1..).unwrap_or_default()
        } else {
            out.push('$');
            after
        };
    }
    out.push_str(rest);
    if !placed && !arguments.is_empty() {
        out.push_str("\n\n");
        out.push_str(arguments);
    }
    out.trim().to_string()
}

/// Whether the prompt has a place for what follows the command's name.
fn takes_arguments(prompt: &str) -> bool {
    prompt.contains("$ARGUMENTS") || prompt.contains("$1")
}

impl Session {
    /// What the vault tells the assistant now: read from its files at each call.
    pub fn instructions(&self) -> Instructions {
        let Some(root) = self.vault_root.as_deref() else { return Instructions::default() };
        let text = io::read_text(&self.access, &root.join(AGENTS), MAX_BYTES).unwrap_or_default();
        let mut out = read(&text, AGENTS);
        if let Some((end, _)) = out.told.char_indices().nth(MAX_TOLD) {
            out.told.truncate(end);
            out.told.push_str("\n[cut: the rest is too long]");
        }
        if let Some(settings) = self.settings_dir() {
            self.commands_of(root, &settings.join("commands"), &mut out.commands);
        }
        self.commands_of(root, &root.join(CLAUDE_COMMANDS), &mut out.commands);
        out
    }

    /// The commands defined by the files of a folder, each named after its file.
    fn commands_of(&self, root: &Path, dir: &Path, commands: &mut Vec<Defined>) {
        let mut files = io::list_files(&self.access, dir, MAX_COMMANDS).unwrap_or_default();
        files.sort();
        for (file, _) in files {
            let Some(name) = file.strip_suffix(".md").filter(|n| right_name(n)) else { continue };
            let path = dir.join(&file);
            let Ok(text) = io::read_text(&self.access, &path, MAX_BYTES) else { continue };
            let description = match pyrite_formats::text_properties(&text).remove("description") {
                Some(PropValue::Text(d)) => d,
                _ => String::new(),
            };
            let body = Document::from_text(&text).map(|_| after_frontmatter(&text)).unwrap_or_default();
            let from = path.strip_prefix(root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            define(commands, name, &description, body.trim().to_string(), &from);
        }
    }

    /// What `text`, typed in the chat, is: a message, or a call to a command, its name at the
    /// very start. A name nobody knows is text.
    pub fn typed_in_chat(&self, text: &str) -> Typed {
        let Some((name, after)) = named(text.trim()) else { return Typed::Text };
        let argument = after.trim();
        if let Some((_, id, param)) = BUILT_IN.iter().find(|(n, ..)| *n == name) {
            let params = match param {
                Some(param) if !argument.is_empty() => json!({ *param: self.model_meant(param, argument) }),
                _ => json!({}),
            };
            return Typed::Run(id, params);
        }
        match self.instructions().commands.into_iter().find(|c| c.name == name) {
            Some(command) => Typed::Say(filled(&command.prompt, argument)),
            None => Typed::Text,
        }
    }

    /// `/model gemma`: the first model whose name holds what was typed; other parameters as typed.
    fn model_meant(&self, param: &str, typed: &str) -> String {
        let wanted = typed.to_lowercase();
        let found = |m: &crate::chat::ModelRow| m.model.to_lowercase().contains(&wanted);
        let models = if param == "model" { self.chat.models() } else { Vec::new() };
        models.into_iter().find(found).map_or_else(|| typed.to_string(), |m| m.model)
    }

    /// The commands for a name being typed, best first; all of them for an empty one, Pyrite's
    /// first.
    pub fn slash_commands(&self, typed: &str) -> Vec<Offered> {
        let defined = self.instructions().commands;
        let own = BUILT_IN.iter().map(|(name, id, param)| Offered {
            name: (*name).to_string(),
            description: self.registry().get(id).map_or("", |c| c.label).to_string(),
            from: (*id).to_string(),
            built_in: true,
            argument: param.is_some(),
            hides: defined.iter().find(|c| c.name == *name).map(|c| c.from.clone()),
        });
        let theirs = defined.iter().filter(|c| BUILT_IN.iter().all(|(n, ..)| *n != c.name)).map(|c| Offered {
            name: c.name.clone(),
            description: c.description.clone(),
            from: c.from.clone(),
            built_in: false,
            argument: takes_arguments(&c.prompt),
            hides: None,
        });
        // The start of a name before the middle of one, a name before what is said of it.
        let place = |o: &Offered| {
            let (name, typed) = (crate::fuzzy::sort_key(&o.name), crate::fuzzy::sort_key(typed));
            match name.find(&typed) {
                Some(0) => Some(0),
                Some(_) => Some(1),
                None => crate::fuzzy::sort_key(&o.description).contains(&typed).then_some(2),
            }
        };
        let mut found: Vec<(i32, Offered)> = own.chain(theirs).filter_map(|o| Some((place(&o)?, o))).collect();
        found.sort_by_key(|(place, _)| *place);
        found.into_iter().map(|(_, o)| o).collect()
    }
}

/// A file's text after its frontmatter.
fn after_frontmatter(text: &str) -> &str {
    let mut at = 0usize;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        at = at.saturating_add(line.len());
        match (i, line.trim_end()) {
            (0, "---") => {}
            (0, _) => return text,
            (_, "---") => return text.get(at..).unwrap_or_default(),
            _ => {}
        }
    }
    text
}

/// Whether `path`, from the vault's root, tells the assistant what to do: only the person
/// writes there. So is every hidden folder, where the settings and the commands are.
pub fn is_the_persons(path: &str) -> bool {
    let parts: Vec<&str> = path.split(['/', '\\']).map(str::trim).filter(|p| !p.is_empty() && *p != ".").collect();
    let hidden = parts.iter().any(|p| p.starts_with('.'));
    let agents = AGENTS.trim_end_matches(".md");
    let name = parts.first().map(|p| p.to_lowercase()).unwrap_or_default();
    hidden || (parts.len() == 1 && name.trim_end_matches(".md").eq_ignore_ascii_case(agents))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_starts_with_a_name_defines_a_command() {
        let text = "# Rules\nBe brief.\n\n/sum-up Sum up the note. $ARGUMENTS\nIn French.\n\n/etc/fstab is a file\n\\/no text\n\n```\n/in-code x\n```\n/résumé\n  Une phrase.\n/still-it\n\n/empty\n\n/sum-up again\n\nEnd.";
        let found = read(text, AGENTS);
        let names: Vec<&str> = found.commands.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["sum-up", "résumé"], "a path, code, an escape, nothing said, a name taken: none");
        assert_eq!(found.commands[0].prompt, "Sum up the note. $ARGUMENTS\nIn French.");
        assert_eq!(found.commands[0].description, "Sum up the note. …");
        assert_eq!(found.commands[1].prompt, "Une phrase.\n/still-it", "up to the blank line, whatever is on them");
        assert_eq!(
            found.told,
            "# Rules\nBe brief.\n\n\n/etc/fstab is a file\n\\/no text\n\n```\n/in-code x\n```\n\n\n\nEnd."
        );
    }

    #[test]
    fn what_follows_the_name_goes_in_its_place() {
        assert_eq!(filled("Say $ARGUMENTS twice: $ARGUMENTS.", " a b "), "Say a b twice: a b.");
        assert_eq!(filled("From $1 to $2, $9 $5.00 $", "x y"), "From x to y,  .00 $");
        assert_eq!(filled("Sum up.", "in German"), "Sum up.\n\nin German");
        assert_eq!(filled("Sum up. $ARGUMENTS", ""), "Sum up.");
        assert_eq!(filled("$ARGUMENTS", "$1 $ARGUMENTS"), "$1 $ARGUMENTS", "what is typed holds no place");
    }

    #[test]
    fn a_vaults_files_define_commands_and_pyrites_names_win() {
        let dir = std::env::temp_dir().join(format!("pyrite-slash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for folder in [".pyrite/commands", ".claude/commands"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let front = "---\ndescription: Weekly review\nargument-hint: week\n---\n\nReview week $1.\n\nThen stop.\n";
        std::fs::write(dir.join(".pyrite/commands/week.md"), front).unwrap();
        std::fs::write(dir.join(".claude/commands/week.md"), "Claude's").unwrap();
        std::fs::write(dir.join(".claude/commands/fix.md"), "# Fix it\nAll of it.").unwrap();
        std::fs::write(dir.join("AGENTS.md"), "/fix Mine.\n\n/stop Mine too.").unwrap();
        let mut s = Session::new(Document::new());
        s.access = crate::FileAccess::Unrestricted;
        s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
        let commands = s.instructions().commands;
        let of = |name: &str| commands.iter().find(|c| c.name == name).unwrap();
        assert_eq!((of("fix").prompt.as_str(), of("fix").from.as_str()), ("Mine.", AGENTS));
        assert_eq!(of("week").description, "Weekly review");
        assert_eq!(s.typed_in_chat("/week 51"), Typed::Say("Review week 51.\n\nThen stop.".into()));
        assert_eq!(s.typed_in_chat("/stop"), Typed::Run("chat.stop", json!({})));
        assert_eq!(s.typed_in_chat("/mode auto"), Typed::Run("chat.setMode", json!({"mode": "auto"})));
        for text in ["say /fix", "/nobody", "/etc/fstab", "/"] {
            assert_eq!(s.typed_in_chat(text), Typed::Text, "{text}");
        }
        let names = |typed: &str| s.slash_commands(typed).into_iter().map(|o| o.name).collect::<Vec<_>>();
        assert_eq!(names("st"), ["stop", "history", "memory"], "the start of a name first, then what is said of it");
        assert_eq!(names("weekly"), ["week"], "by what is said of it");
        let hidden = s.slash_commands("stop");
        assert_eq!(hidden.first().and_then(|o| o.hides.as_deref()), Some(AGENTS));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_person_writes_the_instructions() {
        for path in ["AGENTS.md", "agents", "./AGENTS.md", ".claude/commands/x.md", "a/.pyrite/x", "\\AGENTS.md"] {
            assert!(is_the_persons(path), "{path}");
        }
        for path in ["Notes/AGENTS.md", "Agents of change.md", "a.md"] {
            assert!(!is_the_persons(path), "{path}");
        }
    }
}
