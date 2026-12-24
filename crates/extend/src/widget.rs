//! What a module draws, as a tree that says what things are and never where they go. The window lays
//! it out with the theme; an agent reads it as JSON; a test compares it.
//!
//! A click does one thing only: it runs an [`Action`], a command by its id with its parameters. So
//! whatever a module's view offers, the keyboard, the command line and an agent can do as well.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Most widgets drawn in one tree. Past it, the rest is left out ([`Widget::bounded`]).
pub const MAX_WIDGETS: usize = 50_000;
/// How deep a tree goes.
pub const MAX_DEPTH: usize = 24;

/// A command to run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Action {
    /// Its id.
    pub command: String,
    /// Its parameters (`null`: none).
    pub params: Value,
    /// The parameters the window asks the person for first, in a form that starts with those above;
    /// one the command needs and that isn't given is asked for anyway.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ask: Vec<String>,
}

impl Action {
    /// Run `command` with `params`.
    pub fn new(command: impl Into<String>, params: Value) -> Action {
        Action { command: command.into(), params, ask: Vec::new() }
    }

    /// The same, once the person looked at these parameters.
    pub fn asking(mut self, params: &[&str]) -> Action {
        self.ask = params.iter().map(|p| p.to_string()).collect();
        self
    }

    /// Open the note at `path`, at `line` when there is one.
    pub fn open(path: &str, line: Option<usize>) -> Action {
        match line {
            Some(line) => Action::new("note.openAt", serde_json::json!({"path": path, "line": line})),
            None => Action::new("file.open", serde_json::json!({"path": path})),
        }
    }
}

/// How a text is said.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tone {
    /// As the note's text.
    #[default]
    Plain,
    /// In passing.
    Faint,
    /// Stressed.
    Strong,
    /// Something is wrong.
    Error,
}

/// A piece of what a module draws.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Widget {
    /// Its children one under the other.
    Column {
        /// From the top.
        children: Vec<Widget>,
    },
    /// Its children side by side, on several rows when they don't fit.
    Row {
        /// In reading order.
        children: Vec<Widget>,
    },
    /// A text, as it is.
    Text {
        /// The text.
        text: String,
        /// How it is said.
        #[serde(default)]
        tone: Tone,
    },
    /// Markdown, as Reading view shows it, its tables, its code and its callouts too; its links lead
    /// where they lead in a note.
    Markdown {
        /// Its lines.
        text: String,
    },
    /// A heading.
    Heading {
        /// Its text, in Markdown.
        text: String,
        /// From 1 to 6.
        level: u8,
    },
    /// A list: a bullet before each item.
    List {
        /// Its items.
        items: Vec<Widget>,
    },
    /// A task: its box, its text, what is nested in it.
    Task {
        /// What is between its brackets.
        status: char,
        /// Its text, in Markdown.
        text: String,
        /// What a click on its box runs.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        toggle: Option<Action>,
        /// What a click on its note's name, shown after it, runs; the name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<(String, Action)>,
        /// What is nested in it.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        children: Vec<Widget>,
    },
    /// A table.
    Table {
        /// Its columns' names.
        columns: Vec<String>,
        /// Its rows, each a widget per column.
        rows: Vec<Vec<Widget>>,
    },
    /// Something to press.
    Button {
        /// What it says; with an icon, what it says when hovered.
        label: String,
        /// The name of its icon, shown instead of its label.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        icon: String,
        /// It shows pressed.
        #[serde(default)]
        active: bool,
        /// What it runs.
        action: Action,
    },
    /// A text that leads somewhere.
    Link {
        /// The text.
        text: String,
        /// What it runs.
        action: Action,
    },
    /// A short value in a box of its own, after its name if it has one.
    Pill {
        /// The name.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        key: String,
        /// The value.
        value: String,
    },
    /// How far something is.
    Progress {
        /// From 0 to `max`.
        value: f64,
        /// The end.
        max: f64,
    },
    /// Cells of one size in rows, as a month's days.
    Grid {
        /// How many cells make a row.
        columns: usize,
        /// The cells, row after row.
        cells: Vec<Cell>,
    },
    /// Columns of cards, which are moved from one to another.
    Board {
        /// Its columns.
        lanes: Vec<Lane>,
        /// The command that moves a card (`from`, `card`, `to`, `before`: places from 0), when they
        /// can be.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        moves: String,
    },
    /// Something to set: a switch, a text, a colour.
    Field(Field),
    /// A line across.
    Rule,
}

/// Something to set, with its name before it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Field {
    /// Its name.
    pub label: String,
    /// A line under it.
    pub description: String,
    /// What it holds.
    pub kind: FieldKind,
    /// What it holds now.
    pub value: Value,
    /// What runs when it changes, with the new value as its parameter `param`.
    pub action: Action,
    /// The name of that parameter.
    pub param: String,
}

/// What a [`Field`] holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldKind {
    /// On or off.
    #[default]
    Toggle,
    /// A text.
    Text,
    /// A number between two others, by steps.
    #[allow(missing_docs)]
    Number { min: f64, max: f64, step: f64, slider: bool },
    /// One of these.
    Choice(Vec<crate::Choice>),
    /// A colour, `#rrggbb`.
    Color,
}

/// A cell of a [`Widget::Grid`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cell {
    /// Its text.
    pub text: String,
    /// How it is said.
    pub tone: Tone,
    /// It is the one chosen.
    pub selected: bool,
    /// It is today, or what stands for it.
    pub current: bool,
    /// Dots under its text.
    pub dots: usize,
    /// What it says when hovered.
    pub hint: String,
    /// What a click runs.
    pub action: Option<Action>,
}

/// A column of a [`Widget::Board`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Lane {
    /// Its name, in Markdown.
    pub title: String,
    /// What is said beside it: how many cards it holds.
    pub detail: String,
    /// Its cards.
    pub cards: Vec<Card>,
    /// What adds a card to it: the window asks for the text the command misses.
    pub add: Option<Action>,
    /// What else can be done with it, in a menu: a name each.
    pub menu: Vec<(String, Action)>,
}

/// A card of a [`Lane`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Card {
    /// What is between its brackets, when it shows a box.
    pub status: Option<char>,
    /// Its text, in Markdown.
    pub text: String,
    /// What a click on its box runs.
    pub toggle: Option<Action>,
    /// What a double click runs.
    pub open: Option<Action>,
    /// What else can be done with it, in a menu: a name each.
    pub menu: Vec<(String, Action)>,
}

impl Widget {
    /// A plain text.
    pub fn text(text: impl Into<String>) -> Widget {
        Widget::Text { text: text.into(), tone: Tone::Plain }
    }

    /// A text said in passing.
    pub fn faint(text: impl Into<String>) -> Widget {
        Widget::Text { text: text.into(), tone: Tone::Faint }
    }

    /// Why something can't be drawn.
    pub fn error(text: impl Into<String>) -> Widget {
        Widget::Text { text: text.into(), tone: Tone::Error }
    }

    /// Markdown.
    pub fn markdown(text: impl Into<String>) -> Widget {
        Widget::Markdown { text: text.into() }
    }

    /// `children` one under the other.
    pub fn column(children: Vec<Widget>) -> Widget {
        Widget::Column { children }
    }

    /// `children` side by side.
    pub fn row(children: Vec<Widget>) -> Widget {
        Widget::Row { children }
    }

    /// Whether it only says that something is wrong.
    pub fn is_error(&self) -> bool {
        matches!(self, Widget::Text { tone: Tone::Error, .. })
    }

    /// The same tree with what is past [`MAX_WIDGETS`] and [`MAX_DEPTH`] left out: whoever draws it
    /// can go down it without asking.
    pub fn bounded(self) -> Widget {
        let mut left = MAX_WIDGETS;
        self.cut(0, &mut left).unwrap_or_else(|| Widget::text(""))
    }

    fn cut(self, depth: usize, left: &mut usize) -> Option<Widget> {
        if depth >= MAX_DEPTH || *left == 0 {
            return None;
        }
        *left -= 1;
        let all = |list: Vec<Widget>, left: &mut usize| -> Vec<Widget> {
            list.into_iter()
                .map_while(|w| if *left == 0 { None } else { Some(w.cut(depth + 1, left)) })
                .flatten()
                .collect()
        };
        Some(match self {
            Widget::Column { children } => Widget::Column { children: all(children, left) },
            Widget::Row { children } => Widget::Row { children: all(children, left) },
            Widget::List { items } => Widget::List { items: all(items, left) },
            Widget::Task { status, text, toggle, from, children } => {
                Widget::Task { status, text, toggle, from, children: all(children, left) }
            }
            Widget::Table { columns, rows } => {
                let mut kept = Vec::new();
                for row in rows {
                    if *left == 0 {
                        break;
                    }
                    kept.push(all(row, left));
                }
                Widget::Table { columns, rows: kept }
            }
            Widget::Grid { columns, mut cells } => {
                cells.truncate(*left);
                *left -= cells.len();
                Widget::Grid { columns: columns.clamp(1, 366), cells }
            }
            Widget::Board { mut lanes, moves } => {
                for lane in &mut lanes {
                    lane.cards.truncate(*left);
                    *left -= lane.cards.len();
                }
                Widget::Board { lanes, moves }
            }
            Widget::Heading { text, level } => Widget::Heading { text, level: level.clamp(1, 6) },
            other => other,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tree_is_the_same_as_json() {
        let tree = Widget::column(vec![
            Widget::Heading { text: "Books".into(), level: 3 },
            Widget::Task {
                status: ' ',
                text: "read".into(),
                toggle: Some(Action::new("ext.tasks.toggle", json!({"line": 3}))),
                from: None,
                children: vec![],
            },
            Widget::Table { columns: vec!["File".into()], rows: vec![vec![Widget::markdown("[[A]]")]] },
        ]);
        let json = serde_json::to_value(&tree).unwrap();
        assert_eq!(json["children"][0], json!({"type": "heading", "text": "Books", "level": 3}));
        assert_eq!(serde_json::from_value::<Widget>(json).unwrap(), tree);
    }

    /// A tree from an extension is as hostile as a file: too deep, too long, it is cut.
    #[test]
    fn a_tree_too_deep_or_too_long_is_cut() {
        let deep = (0..5_000).fold(Widget::text("x"), |w, _| Widget::column(vec![w]));
        let mut depth = 0;
        let mut at = &deep.bounded();
        while let Widget::Column { children } = at {
            depth += 1;
            let Some(first) = children.first() else { break };
            at = first;
        }
        assert_eq!(depth, MAX_DEPTH);
        let rows = (0..60_000).map(|_| vec![Widget::text("a"), Widget::text("b")]).collect();
        let Widget::Table { rows, .. } = (Widget::Table { columns: vec![], rows }).bounded() else { panic!() };
        assert!(rows.len() <= MAX_WIDGETS / 2 && rows.len() > 1_000);
    }
}
