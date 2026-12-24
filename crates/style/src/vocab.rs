//! The style tree's vocabulary: every node Pyrite paints (tag, classes, states, where it
//! sits) and the custom properties of the built-in theme. Painters only use these nodes
//! (tests check the renderer and the UI against this list), so a selector naming anything else
//! can never match: [`lint`] reports it as a warning, the way a type checker would.

use serde::Serialize;

use crate::State;
use crate::parse::{Compound, Diagnostic, Level, Stylesheet};

/// One kind of node.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct NodeDef {
    /// What selectors call it.
    pub tag: &'static str,
    /// The classes it may carry.
    pub classes: &'static [&'static str],
    /// The states (pseudo-classes) it may be in.
    pub states: &'static [&'static str],
    /// The tags it appears under.
    pub parents: &'static [&'static str],
    /// What it is, for the theme's author.
    pub doc: &'static str,
}

const fn node(
    tag: &'static str,
    classes: &'static [&'static str],
    states: &'static [&'static str],
    parents: &'static [&'static str],
    doc: &'static str,
) -> NodeDef {
    NodeDef { tag, classes, states, parents, doc }
}

/// Classes every line of the editor may carry.
pub const LINE_CLASSES: &[&str] = &["is-active", "is-source", "is-folded"];
/// The tags of the editor's lines (one element per Markdown source line).
pub const LINE_TAGS: &[&str] = &["p", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "li", "pre", "tr", "div"];
const INLINE_PARENTS: &[&str] =
    &["p", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "li", "th", "td", "a", "strong", "em", "del", "mark"];
const LINE: &[&str] = LINE_CLASSES;
const P: &[&str] = &["footnote-def", "is-active", "is-source", "is-folded"];
const LI: &[&str] = &["ul", "ol", "task", "done", "is-active", "is-source", "is-folded"];
const PRE: &[&str] = &["fence", "is-first", "is-last", "is-active", "is-source", "is-folded"];
const TR: &[&str] = &["head", "delimiter", "is-active", "is-source", "is-folded"];
const DIV: &[&str] = &["math-block", "is-active", "is-source", "is-folded"];
const QUOTE: &[&str] = &[
    "is-active",
    "is-source",
    "is-folded",
    "is-last",
    "callout",
    "callout-title",
    "callout-note",
    "callout-abstract",
    "callout-info",
    "callout-todo",
    "callout-tip",
    "callout-success",
    "callout-question",
    "callout-warning",
    "callout-failure",
    "callout-danger",
    "callout-bug",
    "callout-example",
    "callout-quote",
];

/// Every node of the style tree.
pub const NODES: &[NodeDef] = &[
    node(
        "app",
        &["theme-light", "theme-dark", "is-mobile"],
        &[],
        &[],
        "the root (`:root`); its classes: the colour scheme, and `.is-mobile` on a touch screen (a phone, a tablet), where the window packs its lists for a finger",
    ),
    node(
        "titlebar",
        &[],
        &[],
        &["app"],
        "the window's top bar: the side panels' toggles, the icon, the tabs, the window's buttons",
    ),
    node(
        "toolbar",
        &[],
        &[],
        &["app"],
        "the column of buttons at the left (the ribbon), under the left panel's toggle",
    ),
    node(
        "button",
        &["is-active", "close", "table-add", "fold"],
        &["hover", "active", "disabled"],
        &["titlebar", "toolbar", "formatbar", "navbar", "tabbar", "tab", "sidebar", "editor"],
        "a button: in the title bar (`.close`: the window's close button), the toolbar or the formatting bar, New Tab in the tab bar, a tab's close button, a side panel's view or footer (`.is-active`: the view shown, a side panel shown), a table's `+` in the note (`.table-add`: a row under it, a column at its right), a heading's or list item's fold arrow in the note's margin (`.fold`; `.is-active`: folded)",
    ),
    node(
        "formatbar",
        &["top", "bottom"],
        &[],
        &["app"],
        "the bar of Markdown formatting buttons, in the note's frame (`.top`: above the note, `.bottom`: under it)",
    ),
    node(
        "banner",
        &["remote"],
        &[],
        &["app"],
        "a question at the top of the note (`.remote`: whether to show its pictures from the internet)",
    ),
    node("tabbar", &[], &[], &["app"], "the tabs above the note"),
    node("tab", &["is-active"], &["hover"], &["tabbar"], "a tab: its note's name (`.is-active`: the note shown)"),
    node(
        "sidebar",
        &["explorer", "backlinks"],
        &[],
        &["app"],
        "a side panel: the file explorer (left), the backlinks (right)",
    ),
    node("h2", &[], &[], &["sidebar"], "a panel's heading"),
    node(
        "div",
        &["chat-waiting"],
        &[],
        &["sidebar"],
        "the chat's assistant at work, where its next words will come (its icon: `--chat-waiting-icon`)",
    ),
    node(
        "span",
        &["chat-waiting-icon", "wait-star", "wait-crystal", "wait-ring", "wait-dots"],
        &[],
        &["div"],
        "the icon of the assistant at work, with the icon's name as a class; `rotate` and `scale` move it",
    ),
    node(
        "span",
        &["chat-waiting-label"],
        &[],
        &["div"],
        "what the assistant at work is doing, when it says nothing yet",
    ),
    node("span", &["chat-waiting-time"], &[], &["div"], "how long the assistant's turn has taken, past a second"),
    node(
        "div",
        &["chat-steps"],
        &["hover"],
        &["sidebar"],
        "in the chat, the line that sums up the assistant's steps (what it thought, the notes it searched and read); a click unfolds them",
    ),
    node(
        "div",
        &["chat-step", "is-failed"],
        &["hover"],
        &["sidebar"],
        "one of the assistant's steps, once they are unfolded (`.is-failed`: a call that didn't run as asked); a click shows what it holds",
    ),
    node("span", &["chat-fold"], &[], &["div"], "the chevron after a line of the assistant's steps"),
    node(
        "div",
        &["chat-spent"],
        &[],
        &["sidebar"],
        "in the chat, what a turn cost, after its answer: the model, the time, the tokens read and written, their speed; in full when hovered",
    ),
    node(
        "span",
        &["chat-full", "is-high"],
        &["hover"],
        &["sidebar"],
        "in the chat, beside the model's name, how full of the conversation it is; is-high once its beginning is about to be summed up; hover",
    ),
    node(
        "div",
        &["chat-change"],
        &[],
        &["sidebar"],
        "in the chat, a note the assistant changed or created, under its steps; `span.chat-put-back` at its end puts the change back",
    ),
    node("span", &["chat-put-back"], &["hover"], &["div"], "the end of a change's line in the chat that puts it back"),
    node(
        "div",
        &["chat-question"],
        &[],
        &["sidebar"],
        "a change the assistant asks to make, boxed above the chat's field, with the buttons that answer",
    ),
    node(
        "span",
        &["chat-removed", "chat-added"],
        &[],
        &["div"],
        "a line a change asked removes (`.chat-removed`) or writes (`.chat-added`)",
    ),
    node(
        "input",
        &["plain"],
        &["focus"],
        &["sidebar"],
        "a panel's field: its box (a search's has a magnifier in its left padding, in `--text-faint`; `.plain` has none)",
    ),
    node(
        "item",
        &[
            "folder",
            "note",
            "action",
            "section",
            "is-active",
            "is-selected",
            "is-drop-target",
            "title",
            "detail",
            "danger",
        ],
        &["hover", "disabled"],
        &["sidebar", "palette", "editor", "menu", "properties"],
        "a row: a file or folder, a backlink, a command or a note in the palette, a suggested link, an action in an empty tab, a context menu's command (`.title`: its heading, `.detail`: a line about what it acts on, such as a file's dates, `.danger`: what deletes, `.section`: a panel's section header such as Unlinked mentions, or the heading of a note's properties, which folds them; in the file explorer, `.is-selected`: one of the rows selected, `.is-drop-target`: the folder a dragged row would move into)",
    ),
    node(
        "menu",
        &["sheet"],
        &[],
        &["app"],
        "a context menu (its rows are `item`s with their command's icon); `.sheet`: on a narrow window, a menu risen from the foot of the window, across it",
    ),
    node(
        "cell",
        &["is-selected"],
        &[],
        &["menu"],
        "a square of the table picker (Insert Table…): `.is-selected` within the size chosen",
    ),
    node(
        "graph",
        &["is-map"],
        &[],
        &["app"],
        "the graph view: its background; its colour, font and size are the dots' labels; `.is-map`: laid out by subject, its background the sea",
    ),
    node(
        "region",
        &["hue-1", "hue-2", "hue-3", "hue-4", "hue-5", "hue-6", "hue-7", "hue-8", "part"],
        &[],
        &["graph"],
        "a region of the map: `background` is its land, its top `border` its coast, whose colour its notes' dots have, `color` and its font are its name's; `.hue-1`…`.hue-8`: one of eight, neighbours apart; `.part`: the name of a smaller subject in it",
    ),
    node(
        "question",
        &[],
        &[],
        &["graph"],
        "what was asked of the map, where it belongs: `background` is the middle of a disc that fades out, `border` the ring around its place, `color` and the font its words",
    ),
    node(
        "node",
        &["is-active", "unresolved", "tag", "group-1", "group-2", "group-3", "group-4", "group-5", "group-6"],
        &["hover"],
        &["graph"],
        "a dot of the graph: `background` fills it, `border` rings it, `padding` is its radius (it grows with its links); `.is-active`: the active note, `.unresolved`: a missing note, `.tag`: a tag, `.group-1`…`.group-6`: a note in a top-level folder",
    ),
    node(
        "link",
        &["is-active"],
        &[],
        &["graph"],
        "a line of the graph, drawn with its border's width and colour (`.is-active`: touching the dot under the pointer)",
    ),
    node(
        "canvas",
        &[],
        &[],
        &["app"],
        "a canvas board: its background; its colour is the dots of the plane; its font is the arrows' labels",
    ),
    node(
        "card",
        &[
            "text",
            "file",
            "link",
            "group",
            "is-selected",
            "color-1",
            "color-2",
            "color-3",
            "color-4",
            "color-5",
            "color-6",
        ],
        &["hover"],
        &["canvas"],
        "a card of a canvas: `.text`, `.file` (a note or a picture), `.link` (a web page), `.group` (a frame around cards, its label above it); `.color-1`…`.color-6`: the card's colour; `.is-selected`",
    ),
    node("arrow", &["is-selected"], &[], &["canvas"], "an arrow of a canvas, drawn with its border's width and colour"),
    node("base", &[], &[], &["app"], "a base in its tab (`bases.*`): its background, font and text"),
    node(
        "map",
        &[],
        &[],
        &["base"],
        "a base's map view: its sea (`background`), the names of countries and towns (`color`)",
    ),
    node(
        "land",
        &[],
        &[],
        &["map"],
        "a base's map: the land (`background`) and the borders (`border-color`, `border-width`)",
    ),
    node(
        "marker",
        &[],
        &["hover"],
        &["map"],
        "a note on a base's map: its pin (`background`, `border-color`), its name (`color`)",
    ),
    node(
        "bar",
        &[],
        &[],
        &["base", "media"],
        "a base's toolbar (the views, the count, sort, filter, properties, group, search), or a picture's or a PDF's (pages, zoom, turn, find)",
    ),
    node("th", &[], &["hover"], &["base"], "a base table's column heading"),
    node("tr", &[], &["hover"], &["base"], "a base table's row"),
    node("td", &["is-selected"], &[], &["base"], "a base table's cell (`.is-selected`: in the selected range)"),
    node(
        "group",
        &["error"],
        &[],
        &["base", "media"],
        "a base's group heading (`.error`: what its filters or formulas can't read), or why a media file can't be shown",
    ),
    node("summary", &[], &[], &["base"], "a base table's row of summaries"),
    node("column", &[], &[], &["base"], "a column of a base's board, one per group"),
    node(
        "media",
        &["image", "pdf", "audio", "video"],
        &[],
        &["app"],
        "a picture, a PDF, a sound or a video in its tab (`media.*`): its background around the picture or the pages",
    ),
    node("page", &["is-current"], &[], &["media"], "a PDF's page in its tab (`.is-current`: the page the bar shows)"),
    node(
        "found",
        &["is-current"],
        &[],
        &["media"],
        "a place a PDF's search found, over its page (`.is-current`: the one shown)",
    ),
    node("statusbar", &[], &[], &["app"], "the bar at the bottom: word count, view, last message"),
    node(
        "navbar",
        &["floating", "docked"],
        &[],
        &["app"],
        "a phone's navigation buttons: a pill over the note (`.floating`), or a bar at the bottom (`.docked`)",
    ),
    node(
        "notice",
        &[],
        &[],
        &["app"],
        "a message shown a moment over the top of the window, then gone (a phone's toast)",
    ),
    node(
        "palette",
        &[],
        &[],
        &["app"],
        "the command palette, the Quick Switcher and the link suggestions (also dialogs)",
    ),
    node("popover", &[], &[], &["app"], "a link's page preview, shown over the window"),
    node("input", &[], &[], &["palette"], "the palette's search field"),
    node(
        "switch",
        &["is-enabled"],
        &["hover"],
        &["app"],
        "an on/off switch (settings, the graph's filters): `background` is its track, `color` its knob, `padding` the room around the knob; `.is-enabled` when on",
    ),
    node("kbd", &[], &[], &["item"], "a command's shortcut"),
    node("kbd", &[], &[], &["statusbar"], "a shortcut hint's keys, in the status bar"),
    node("span", &["hint"], &[], &["statusbar"], "what a shortcut hint's keys do"),
    node(
        "span",
        &["recording"],
        &[],
        &["statusbar"],
        "while the audio recorder records: its time, and a dot in `caret-color`; a click stops it",
    ),
    node("span", &["misspelled"], &[], &["editor"], "the colour of the wavy line under a misspelled word"),
    node("span", &["search-match"], &[], &["editor"], "the background of a search's matches in the note (Vim's `/`)"),
    node("span", &["line-number"], &[], &["editor"], "a line's number in the margin (Settings › Editor)"),
    node("span", &["indent-guide"], &[], &["editor"], "the colour of the vertical lines marking indent levels"),
    node("editor", &[], &[], &["app"], "the note"),
    node("properties", &[], &[], &["editor", "sidebar"], "a note's properties, on top of it and in the side panel"),
    node("span", &["property-key"], &[], &["properties"], "a property's name"),
    node("pill", &[], &[], &["properties"], "an item of a list property"),
    node("p", P, &[], &["editor"], "a paragraph line (`.footnote-def`: a footnote's definition, `[^1]: …`)"),
    node("h1", LINE, &[], &["editor"], "a heading line, `#`"),
    node("h1", &["inline-title"], &[], &["editor"], "the note's name on top of it (its inline title)"),
    node("h2", LINE, &[], &["editor"], "a heading line, `##`"),
    node("h3", LINE, &[], &["editor"], "a heading line, `###`"),
    node("h4", LINE, &[], &["editor"], "a heading line, `####`"),
    node("h5", LINE, &[], &["editor"], "a heading line, `#####`"),
    node("h6", LINE, &[], &["editor"], "a heading line, `######`"),
    node(
        "blockquote",
        QUOTE,
        &[],
        &["editor"],
        "a quote line, `>`; a callout's line (`> [!type]`): `.callout` and its type, `.callout-note`, `.callout-warning`… (aliases share their type's class), the first line also `.callout-title`, the last one shown `.is-last`; `--callout-color` colours it",
    ),
    node(
        "li",
        LI,
        &[],
        &["editor"],
        "a list item line: bullet (`.ul`), numbered (`.ol`), task (`.task`, done: `.done`)",
    ),
    node(
        "pre",
        PRE,
        &[],
        &["editor"],
        "a line of a code block (`.fence`: its fences; while they are hidden, `.is-first` and `.is-last`: its first and last lines)",
    ),
    node("tr", TR, &[], &["editor"], "a table row (`.head`, `.delimiter`)"),
    node(
        "div",
        DIV,
        &[],
        &["editor"],
        "a line of a `$$` display-math block (`.math-block`): rendered, the block's formula, centred, in its colour and size (the first line; the others are hidden); while edited, its TeX",
    ),
    node("th", &[], &[], &["tr"], "a header cell"),
    node("td", &[], &[], &["tr"], "a cell"),
    node(
        "hr",
        &["footnotes"],
        &[],
        &["editor"],
        "Reading view: the rule above the footnotes gathered at the end of the note (its top border)",
    ),
    node(
        "figure",
        &["image", "note", "missing", "audio", "remote"],
        &[],
        &["editor"],
        "an embed under its line: a picture (`.image`), an embedded note's text (`.note`), a name the vault doesn't have (`.missing`), a sound's bar (`.audio`: its button and time in its colour, what has played in its `caret-color`; also in the sound's tab), a picture from the internet not loaded (`.remote`: its address, in its place)",
    ),
    node(
        "div",
        &["mermaid", "error"],
        &[],
        &["editor"],
        "a Mermaid diagram (```` ```mermaid ````) shown in place of its code block: its box, and its font and colour (titles, legends); `.error`: a diagram that can't be drawn, with the reason",
    ),
    node(
        "shape",
        &[
            "node", "cluster", "actor", "note", "frame", "tab", "label", "slice-1", "slice-2", "slice-3", "slice-4",
            "slice-5", "slice-6", "terminal", "done", "crit", "band",
        ],
        &[],
        &["div"],
        "a shape of a diagram, filled with its `background`, stroked with its `border`, its text in its `color`: a flowchart's node (`.node`), a subgraph (`.cluster`), a participant (`.actor`), a note, a `loop`/`alt` box (`.frame`) and its tab (`.tab`), an edge's label (`.label`), a pie's slices (`.slice-1`…`.slice-6`), a state diagram's start, end and forks (`.terminal`), a Gantt chart's finished and critical tasks (`.done`, `.crit`) and sections (`.band`)",
    ),
    node(
        "edge",
        &[
            "dotted", "thick", "lifeline", "series-1", "series-2", "series-3", "series-4", "series-5", "series-6",
            "flow-1", "flow-2", "flow-3", "flow-4", "flow-5", "flow-6",
        ],
        &[],
        &["div"],
        "a line of a diagram, drawn with its border's width and colour, its label in its `color`: `.dotted` (`-.->`, `-->>`), `.thick` (`==>`), `.lifeline` (a participant's, a box's dividers)",
    ),
    node(
        "widget",
        &[],
        &[],
        &["editor", "sidebar"],
        "what an extension draws, in the place of a code block, in a panel or in a tab: its texts' font, size and colour; its top padding is the room between its parts",
    ),
    node("th", &[], &[], &["widget"], "a column's name, in an extension's table"),
    node("td", &[], &[], &["widget"], "a cell of an extension's table"),
    node("li", &["done"], &[], &["widget"], "an item's bullet or a task's box, in an extension's list (`.done`)"),
    node("a", &["from"], &[], &["widget"], "a link an extension draws (`.from`: after a task, the note it is in)"),
    node("button", &["is-active"], &["hover"], &["widget"], "a button an extension draws"),
    node("pill", &[], &[], &["widget"], "a short value an extension draws, after its name (`span.field-key`)"),
    node("progress", &[], &[], &["widget"], "how far something is: its track; `span.bar` is what is done"),
    node(
        "cell",
        &["is-selected", "is-current", "faint", "strong"],
        &["hover"],
        &["widget"],
        "a square of an extension's grid, such as a calendar's day (`.is-current`: today, `.is-selected`: the one open, `.faint`: another month's); `span.dot` is a dot under its text",
    ),
    node("lane", &[], &[], &["widget"], "a column of a board of cards"),
    node("card", &["is-selected"], &["hover"], &["widget"], "a card of a board"),
    node("hr", &[], &[], &["widget"], "a line across what an extension draws"),
    node(
        "span",
        &["faint", "strong", "error", "field-key", "dot", "bar"],
        &[],
        &["widget", "pill", "progress", "cell", "lane"],
        "in what an extension draws: a text said in passing, a stressed one, what is wrong, a value's name, a day's dot, a bar's done part",
    ),
    node("strong", &[], &[], INLINE_PARENTS, "`**bold**`"),
    node("em", &[], &[], INLINE_PARENTS, "`*italic*`"),
    node("del", &[], &[], INLINE_PARENTS, "`~~struck~~`"),
    node(
        "mark",
        &["blue", "green", "yellow", "red", "orange", "purple"],
        &[],
        INLINE_PARENTS,
        "`==highlight==`; coloured (Obsidian 1.14: `==🔵words==`) it carries its colour's class",
    ),
    node("code", &[], &[], INLINE_PARENTS, "`` `code` ``"),
    node(
        "a",
        &["wikilink", "external", "embed"],
        &[],
        INLINE_PARENTS,
        "a link: `[[note]]`, `[text](url)`, `![[embed]]`",
    ),
    node(
        "span",
        &[
            "marker",
            "tag",
            "math",
            "math-inline",
            "math-error",
            "comment",
            "footnote",
            "url",
            "escape",
            "bullet",
            "checkbox",
            "callout-icon",
            "callout-fold",
            "footnote-backref",
            "field-key",
            "field-value",
            "date",
            "overdue",
            "detail",
            "hint",
            "location",
            "match",
            "code-keyword",
            "code-string",
            "code-comment",
            "code-number",
            "code-literal",
            "code-type",
            "code-function",
            "code-variable",
            "code-property",
            "code-language",
        ],
        &[],
        &[
            "p",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "blockquote",
            "li",
            "pre",
            "div",
            "th",
            "td",
            "a",
            "span",
            "item",
            "sidebar",
            "editor",
        ],
        "Markdown syntax (`.marker`), `#tag`, `$math$` (`.math`: its TeX as typed; `.math-inline`: rendered; `.math-error`: a command Pyrite can't lay out, in a rendered formula), `%%comment%%`, `[^1]` (its label, raised), a bare URL, `\\*`, a list bullet or task box; a callout title's icon (`.callout-icon`) and fold chevron (`.callout-fold`), drawn in its colour; a gathered footnote's way back (`.footnote-backref`); what an extension dresses in the text: a field's name and value (`.field-key`, `.field-value`), a date (`.date`, `.date.overdue` when it is past), what is said in passing (`.detail`); in a code block's line a token (`.code-keyword`, `.code-string`…, coloured by `--code-*`); in panels and an empty tab a faint hint",
    ),
    node(
        "::selection",
        &[],
        &[],
        &["p", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "li", "pre", "tr", "div"],
        "selected text, under its line (`h1::selection`, or `::selection` for all)",
    ),
];

/// A custom property of the built-in theme: what overriding it changes.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct VarDef {
    /// Its name, with its `--`.
    pub name: &'static str,
    /// What it changes.
    pub doc: &'static str,
}

const fn var(name: &'static str, doc: &'static str) -> VarDef {
    VarDef { name, doc }
}

/// The variables of the built-in theme, by tier: the palette, then what is built from it.
/// Themes usually change only these.
pub const VARIABLES: &[VarDef] = &[
    var("--accent", "the accent colour: links, tags, bullets, the caret, selections (a setting)"),
    var("--background", "the note's background"),
    var("--background-secondary", "panels and bars"),
    var("--background-hover", "a row or button under the pointer"),
    var("--background-code", "code spans and blocks"),
    var("--code-keyword", "keywords in code blocks"),
    var("--code-string", "strings in code blocks"),
    var("--code-comment", "comments in code blocks"),
    var("--code-number", "numbers and literals (`true`, `null`) in code blocks"),
    var("--code-type", "type names in code blocks"),
    var("--code-function", "function names in code blocks"),
    var("--code-variable", "variables (`$HOME`) in code blocks"),
    var("--code-property", "keys (`key:`, attributes) in code blocks"),
    var("--text", "body text"),
    var("--text-muted", "secondary text: quotes, done tasks, folders, panel headings"),
    var("--text-faint", "Markdown syntax, hints, disabled commands"),
    var("--text-on-accent", "text drawn on the accent colour"),
    var("--focus-dim", "how visible the other paragraphs stay in Focus Mode, 0 to 1"),
    var("--text-error", "what deletes or failed: a context menu's Delete"),
    var("--border", "lines between things: table rows, the palette's frame"),
    var("--selection", "selected text (from the accent)"),
    var("--active", "the current row in a panel or the palette (from the accent)"),
    var("--highlight", "`==highlight==`"),
    var("--highlight-blue", "a blue highlight, `==🔵words==`"),
    var("--highlight-green", "a green highlight, `==🟢words==`"),
    var("--highlight-yellow", "a yellow highlight, `==🟡words==`"),
    var("--highlight-red", "a red highlight, `==🔴words==`"),
    var("--highlight-orange", "an orange highlight, `==🟠words==`"),
    var("--highlight-purple", "a purple highlight, `==🟣words==`"),
    var("--math-color", "rendered math (`$…$`, `$$…$$`)"),
    var("--font-interface", "the font of panels and bars (a setting)"),
    var("--font-text", "the font of notes (a setting)"),
    var("--font-monospace", "the font of code (a setting)"),
    var("--font-size", "the note's text size (a setting)"),
    var("--font-size-interface", "the size of panels and bars"),
    var("--line-height", "the note's line height"),
    var("--line-width", "the note's maximum line length"),
    var("--radius", "the corner radius of rows, buttons and code"),
    var("--h1-size", "heading sizes, `h1` to `h6`"),
    var("--h2-size", ""),
    var("--h3-size", ""),
    var("--h4-size", ""),
    var("--h5-size", ""),
    var("--h6-size", ""),
    var("--heading-weight", "the weight of headings"),
    var("--heading-color", "the colour of headings"),
    var("--link", "the colour of links"),
    var("--caret-width", "the caret's thickness"),
    var("--transition-fast", "how long what changes takes to change (`0ms`: at once)"),
    var(
        "--chat-waiting-icon",
        "the icon of the chat's assistant at work: `wait-star`, `wait-crystal`, `wait-ring` or `wait-dots`",
    ),
    var("--chat-waiting-gold", "the colour the chat's waiting icon goes to and back from (pyrite's gold)"),
    var("--mermaid-node-background", "diagrams' nodes and participants"),
    var("--mermaid-node-border", "the outline of diagrams' nodes"),
    var("--mermaid-line-color", "diagrams' edges and arrows"),
    var("--mermaid-cluster-background", "diagrams' subgraphs"),
    var("--mermaid-note-background", "notes in sequence diagrams"),
    var("--graph-node", "the graph's dots"),
    var("--graph-line", "the graph's lines"),
    var("--graph-1", "the dots of notes in top-level folders, one colour per folder (`--graph-1` to `--graph-6`)"),
    var("--graph-2", ""),
    var("--graph-3", ""),
    var("--graph-4", ""),
    var("--graph-5", ""),
    var("--graph-6", ""),
    var("--graph-7", "with the six others, the map's regions"),
    var("--graph-8", ""),
    var("--map-sea", "the map, where no region is"),
    var("--terminal-foreground", "a terminal's text"),
    var("--terminal-background", "a terminal's background"),
    var("--terminal-cursor", "a terminal's cursor"),
    var("--terminal-selection", "text selected in a terminal"),
    var(
        "--terminal-black",
        "a terminal's 16 colours, `--terminal-black` to `--terminal-white` and their `--terminal-bright-…` forms (Settings › Terminal may choose each)",
    ),
    var("--terminal-red", ""),
    var("--terminal-green", ""),
    var("--terminal-yellow", ""),
    var("--terminal-blue", ""),
    var("--terminal-magenta", ""),
    var("--terminal-cyan", ""),
    var("--terminal-white", ""),
    var("--terminal-bright-black", ""),
    var("--terminal-bright-red", ""),
    var("--terminal-bright-green", ""),
    var("--terminal-bright-yellow", ""),
    var("--terminal-bright-blue", ""),
    var("--terminal-bright-magenta", ""),
    var("--terminal-bright-cyan", ""),
    var("--terminal-bright-white", ""),
];

/// Whether `tag` is a node of the tree.
pub fn knows_tag(tag: &str) -> bool {
    NODES.iter().any(|n| n.tag == tag)
}

/// Whether some node `tag` (any tag: `None`) may carry `class`.
pub fn knows_class(tag: Option<&str>, class: &str) -> bool {
    NODES.iter().filter(|n| tag.is_none_or(|t| t == n.tag)).any(|n| n.classes.contains(&class))
}

fn knows_states(tag: Option<&str>, states: u8) -> Result<(), &'static str> {
    for (bit, name) in State::NAMES.iter().enumerate() {
        let b = 1u8 << bit;
        if states & b != 0 && !NODES.iter().filter(|n| tag.is_none_or(|t| t == n.tag)).any(|n| n.states.contains(name))
        {
            return Err(name);
        }
    }
    Ok(())
}

/// Why `c` can never match a node of the tree, if it can't.
fn never(c: &Compound) -> Option<String> {
    let tag = c.tag.as_deref();
    if let Some(t) = tag
        && !knows_tag(t)
    {
        return Some(format!("`{t}` is not a node of Pyrite's style tree"));
    }
    for class in &c.classes {
        if !knows_class(tag, class) {
            return Some(match tag {
                Some(t) => format!("no `{t}` node has the class `.{class}`"),
                None => format!("no node has the class `.{class}`"),
            });
        }
    }
    if let Err(state) = knows_states(tag, c.states) {
        return Some(format!("`:{state}` never applies to {}", tag.unwrap_or("any node")));
    }
    if c.root && tag.is_some_and(|t| t != "app") {
        return Some("`:root` is the `app` node".into());
    }
    for f in &c.filters {
        // `:is(x, y)` can't match when no alternative can; `:not()` always can.
        if f.kind != crate::parse::FilterKind::Not && f.list.iter().all(|x| never(x).is_some()) {
            return f.list.first().and_then(never);
        }
    }
    None
}

/// Warnings for the selectors of `sheet` that can never match: unknown tags, classes or
/// states. The rules still apply (a later Pyrite may add the node).
pub fn lint(sheet: &Stylesheet) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for rule in &sheet.rules {
        for sel in &rule.selectors {
            if let Some(why) = sel.parts.iter().find_map(|(c, _)| never(c)) {
                out.push(Diagnostic {
                    line: rule.line,
                    message: format!("{why}: this selector never matches"),
                    level: Level::Warning,
                });
                if out.len() >= crate::parse::MAX_DIAGNOSTICS {
                    return out;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DEFAULT_CSS, parse};

    #[test]
    fn the_built_in_theme_only_names_nodes_of_the_tree() {
        assert_eq!(lint(&parse(DEFAULT_CSS)), vec![]);
    }

    #[test]
    fn the_built_in_theme_defines_exactly_the_documented_variables() {
        let sheet = parse(DEFAULT_CSS);
        let mut defined: Vec<&str> = sheet
            .rules
            .iter()
            .filter(|r| {
                r.selectors
                    .iter()
                    .any(|s| s.parts.iter().any(|(c, _)| c.root || c.classes.iter().any(|k| k == "theme-dark")))
            })
            .flat_map(|r| r.declarations.iter().map(|d| d.name.as_str()))
            .filter(|n| n.starts_with("--"))
            .collect();
        defined.sort_unstable();
        defined.dedup();
        let mut documented: Vec<&str> = VARIABLES.iter().map(|v| v.name).collect();
        documented.sort_unstable();
        assert_eq!(defined, documented);
    }

    /// Themes override the built-in variables with `:root` or `.theme-dark` and win by source
    /// order: the built-in theme never uses a more specific selector for them.
    #[test]
    fn the_built_in_variables_are_easy_to_override() {
        for r in parse(DEFAULT_CSS).rules.iter().filter(|r| r.declarations.iter().any(|d| d.name.starts_with("--"))) {
            assert!(r.selectors.iter().all(|s| s.specificity <= (1, 0)), "line {}", r.line);
        }
    }

    #[test]
    fn selectors_that_never_match_are_warned_about() {
        let s = parse(
            "h7 { color: red }\nli.urgent { color: red }\nsidebar:checked { color: red }\n\
             :is(h7, h8) { color: red }\nli:not(.x) { color: red }\n.done, h1 { color: red }\nh1:root { color: red }",
        );
        let lines: Vec<usize> = lint(&s).iter().map(|d| d.line).collect();
        assert_eq!(lines, vec![1, 2, 3, 4, 7]);
        assert!(lint(&s).iter().all(|d| d.level == Level::Warning));
    }
}
