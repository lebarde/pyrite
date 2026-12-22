//! Sequence diagrams: participants and actors (`participant A as Alice`), messages (`->>`,
//! `-->>`, `->`, `-->`, `-x`, `--x`, `-)`, `--)`, `<<->>`), notes (`Note right of A`,
//! `Note over A,B`), and the boxes `loop`, `alt`/`else`, `opt`, `par`/`and`, `critical`/
//! `option`, `break`, `rect`. Activations (`activate`, `+`/`-`) are read and not drawn.
//! Laid out in columns (one per participant, as far apart as their messages need) and rows.

use std::collections::HashMap;

use super::{
    Anchor, Error, Geometry, Head, Item, Line, MAX_EDGES, MAX_PARTICIPANTS, Metrics, Outline, Point, Role, Shape, Text,
    clip, label_lines, pt,
};

/// The most nested boxes.
const MAX_NESTING: usize = 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Participant {
    pub id: String,
    pub label: Vec<String>,
    pub actor: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tip {
    None,
    Arrow,
    Cross,
    /// An open arrow, `)`: asynchronous.
    Open,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Left(usize),
    Right(usize),
    Over(usize, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Message {
        from: usize,
        to: usize,
        label: Vec<String>,
        dotted: bool,
        tip: Tip,
        both: bool,
    },
    Note {
        place: Place,
        label: Vec<String>,
    },
    /// A box opens: its kind (`loop`…) and label.
    Open {
        kind: String,
        label: String,
    },
    /// A new section of the open box (`else`, `and`, `option`).
    Section {
        label: String,
    },
    Close,
}

#[derive(Clone, Debug, PartialEq)]
/// A `sequenceDiagram`.
pub struct Sequence {
    /// Who talks, left to right.
    pub participants: Vec<Participant>,
    /// What happens, top to bottom.
    pub events: Vec<Event>,
    /// `autonumber`: messages are numbered.
    pub autonumber: bool,
    /// Its `title`.
    pub title: Option<String>,
}

const ARROWS: &[(&str, bool, Tip, bool)] = &[
    ("<<-->>", true, Tip::Arrow, true),
    ("<<->>", false, Tip::Arrow, true),
    ("-->>", true, Tip::Arrow, false),
    ("->>", false, Tip::Arrow, false),
    ("--x", true, Tip::Cross, false),
    ("-x", false, Tip::Cross, false),
    ("--)", true, Tip::Open, false),
    ("-)", false, Tip::Open, false),
    ("-->", true, Tip::None, false),
    ("->", false, Tip::None, false),
];

struct Parser {
    seq: Sequence,
    ids: HashMap<String, usize>,
    line: usize,
    /// Open boxes: `true` for a drawn box, `false` for `box … end` (a group of participants).
    open: Vec<bool>,
}

impl Parser {
    fn participant(&mut self, id: &str) -> Result<usize, Error> {
        let id = id.trim();
        if id.is_empty() {
            return Err(Error::new(self.line, "a participant's name is missing"));
        }
        if let Some(k) = self.ids.get(id) {
            return Ok(*k);
        }
        if self.seq.participants.len() >= MAX_PARTICIPANTS {
            return Err(Error::new(self.line, format!("more than {MAX_PARTICIPANTS} participants")));
        }
        let id = clip(id, 100);
        self.seq.participants.push(Participant { id: id.clone(), label: label_lines(&id), actor: false });
        let k = self.seq.participants.len().saturating_sub(1);
        self.ids.insert(id, k);
        Ok(k)
    }

    fn push(&mut self, e: Event) -> Result<(), Error> {
        if self.seq.events.len() >= MAX_EDGES.saturating_mul(2) {
            return Err(Error::new(self.line, format!("more than {} messages and notes", MAX_EDGES * 2)));
        }
        self.seq.events.push(e);
        Ok(())
    }
}

/// `word rest` with `word` compared without case.
fn keyword<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let head = text.get(..word.len())?;
    if !head.eq_ignore_ascii_case(word) {
        return None;
    }
    let rest = text.get(word.len()..)?;
    if rest.is_empty() || rest.starts_with(char::is_whitespace) || rest.starts_with(':') {
        Some(rest.trim_start_matches(':').trim())
    } else {
        None
    }
}

pub fn parse(lines: &[(usize, String)]) -> Result<Sequence, Error> {
    let mut p = Parser {
        seq: Sequence { participants: Vec::new(), events: Vec::new(), autonumber: false, title: None },
        ids: HashMap::new(),
        line: 1,
        open: Vec::new(),
    };
    // (The first line written is the diagram's `sequenceDiagram`.)
    for (n, text) in lines.iter().filter(|(_, t)| !t.trim().is_empty()).skip(1) {
        p.line = *n;
        p.read(text.trim().trim_end_matches(';'))?;
    }
    p.line = lines.last().map_or(p.line, |(n, _)| *n);
    if p.open.iter().any(|b| *b) {
        return Err(Error::new(p.line, "a box (`loop`, `alt`…) has no `end`"));
    }
    if p.seq.participants.is_empty() {
        return Err(Error::new(p.line, "the diagram has no participants"));
    }
    Ok(p.seq)
}

impl Parser {
    /// One line of the diagram.
    fn read(&mut self, t: &str) -> Result<(), Error> {
        /// What Pyrite leaves out of the drawing.
        const IGNORED: [&str; 7] = ["activate", "deactivate", "destroy", "link", "links", "properties", "details"];
        if let Some(rest) = keyword(t, "participant") {
            return self.declare(rest, false);
        }
        if let Some(rest) = keyword(t, "actor") {
            return self.declare(rest, true);
        }
        if let Some(rest) = keyword(t, "create") {
            // `create participant A`: the participant is listed like any other.
            if let Some(r) = keyword(rest, "participant").or_else(|| keyword(rest, "actor")) {
                self.participant(r.split_once(" as ").map_or(r, |(id, _)| id))?;
            }
            return Ok(());
        }
        if keyword(t, "autonumber").is_some() {
            self.seq.autonumber = true;
            return Ok(());
        }
        if let Some(rest) = keyword(t, "title") {
            self.seq.title = Some(clip(rest, 200));
            return Ok(());
        }
        if IGNORED.iter().any(|w| keyword(t, w).is_some()) {
            return Ok(());
        }
        if let Some(rest) = keyword(t, "note") {
            return self.note(rest);
        }
        if self.boxes(t)? { Ok(()) } else { self.message(t) }
    }

    /// `participant A as Alice`, an `actor` drawn as a person.
    fn declare(&mut self, rest: &str, actor: bool) -> Result<(), Error> {
        let (id, label) = match rest.split_once(" as ") {
            Some((id, label)) => (id.trim(), Some(label.trim())),
            None => (rest, None),
        };
        let k = self.participant(id)?;
        if let Some(part) = self.seq.participants.get_mut(k) {
            part.actor = actor;
            if let Some(l) = label {
                part.label = label_lines(l);
            }
        }
        Ok(())
    }

    /// `Note left of A: text`, `right of`, `over A,B`.
    fn note(&mut self, rest: &str) -> Result<(), Error> {
        let (head, body) = rest.split_once(':').unwrap_or((rest, ""));
        let place = if let Some(r) = keyword(head, "left of") {
            Place::Left(self.participant(r)?)
        } else if let Some(r) = keyword(head, "right of") {
            Place::Right(self.participant(r)?)
        } else if let Some(r) = keyword(head, "over") {
            let (a, b) = r.split_once(',').unwrap_or((r, r));
            let (a, b) = (self.participant(a)?, self.participant(b)?);
            Place::Over(a.min(b), a.max(b))
        } else {
            return Err(Error::new(self.line, "a note is `Note left of A`, `Note right of A` or `Note over A[,B]`"));
        };
        self.push(Event::Note { place, label: label_lines(body) })
    }

    /// A line that opens a box, cuts it or closes it; `false`: it is none of these.
    fn boxes(&mut self, t: &str) -> Result<bool, Error> {
        const OPENS: [&str; 7] = ["loop", "alt", "opt", "par", "critical", "break", "rect"];
        let opened = OPENS.iter().find_map(|w| Some((*w, keyword(t, w)?)));
        let group = keyword(t, "box").is_some();
        if opened.is_some() || group {
            if self.open.len() >= MAX_NESTING {
                return Err(Error::new(self.line, format!("boxes nest deeper than {MAX_NESTING}")));
            }
            self.open.push(!group);
            if let Some((kind, rest)) = opened.filter(|_| !group) {
                // `rect rgb(…)` is a colour, not a label.
                let label = if kind == "rect" { String::new() } else { clip(rest, 200) };
                self.push(Event::Open { kind: kind.to_string(), label })?;
            }
        } else if let Some(rest) = ["else", "and", "option"].iter().find_map(|w| keyword(t, w)) {
            if self.open.last() != Some(&true) {
                let why = "`else`, `and` and `option` belong in a box (`alt`, `par`, `critical`)";
                return Err(Error::new(self.line, why));
            }
            self.push(Event::Section { label: clip(rest, 200) })?;
        } else if t.eq_ignore_ascii_case("end") {
            match self.open.pop() {
                Some(true) => self.push(Event::Close)?,
                Some(false) => {}
                None => return Err(Error::new(self.line, "`end` without a box to close")),
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    /// A message: `A->>B: text`.
    fn message(&mut self, t: &str) -> Result<(), Error> {
        let (head, body) = t.split_once(':').unwrap_or((t, ""));
        let found = head.char_indices().find_map(|(i, _)| {
            let rest = head.get(i..)?;
            ARROWS.iter().find(|a| rest.starts_with(a.0)).map(|a| (i, *a))
        });
        let Some((i, (arrow, dotted, tip, both))) = found.filter(|(i, _)| *i > 0) else {
            let why = format!("expected a message such as `A->>B: text`, found `{}`", clip(t, 40));
            return Err(Error::new(self.line, why));
        };
        let from = head.get(..i).unwrap_or("");
        let to = head.get(i.saturating_add(arrow.len())..).unwrap_or("").trim().trim_start_matches(['+', '-']);
        let (from, to) = (self.participant(from)?, self.participant(to)?);
        self.push(Event::Message { from, to, label: label_lines(body), dotted, tip, both })
    }
}

// ---------------------------------------------------------------------------------------------
// Layout

fn tip_items(at: Point, dir: f32, tip: Tip, fs: f32, role: Role) -> Vec<Item> {
    let size = fs * 0.65;
    let w = size * 0.45;
    let base = at.x - dir * size;
    match tip {
        Tip::None => Vec::new(),
        Tip::Arrow => vec![Item::Head(Head { points: vec![at, pt(base, at.y - w), pt(base, at.y + w)], role })],
        Tip::Open => {
            vec![Item::Line(Line { points: vec![pt(base, at.y - w), at, pt(base, at.y + w)], role, dashed: false })]
        }
        Tip::Cross => {
            let r = size * 0.4;
            let c = pt(at.x - dir * r, at.y);
            vec![
                Item::Line(Line { points: vec![pt(c.x - r, c.y - r), pt(c.x + r, c.y + r)], role, dashed: false }),
                Item::Line(Line { points: vec![pt(c.x - r, c.y + r), pt(c.x + r, c.y - r)], role, dashed: false }),
            ]
        }
    }
}

/// A box (`loop`, `alt`…) still open: where it started, its sections, and the columns its
/// content touches (it is drawn around them).
struct OpenBox {
    kind: String,
    label: String,
    top: f32,
    sections: Vec<(f32, String)>,
    cols: Option<(usize, usize)>,
}

/// One line of text (or several), at the font's size, not bold.
fn text(at: Point, lines: Vec<String>, role: Role, anchor: Anchor) -> Item {
    Item::Text(Text { at, lines, role, anchor, size: 1.0, bold: false, width: 0.0 })
}

/// A message's label, numbered when the diagram says `autonumber` (`k` from 0).
fn numbered(seq: &Sequence, k: usize, label: &[String]) -> Vec<String> {
    let mut l = label.to_vec();
    if seq.autonumber
        && let Some(first) = l.first_mut()
    {
        *first = format!("{}. {first}", k.saturating_add(1));
    }
    l
}

/// Laid out in columns, one per participant, and rows, one per event, top to bottom: the
/// columns as far apart as the messages and notes between them need ([`columns`]), then the
/// events placed in turn ([`Board`]), then the lifelines behind and the participants on top
/// and at the bottom.
pub fn layout(seq: &Sequence, m: &Metrics<'_>) -> Geometry {
    let (fs, lh) = (m.fs(), m.line_h());
    let n = seq.participants.len();
    let pad = fs * 0.9;
    let boxes: Vec<(f32, f32)> = seq
        .participants
        .iter()
        .map(|p| {
            let (tw, th) = m.text_size(&p.label, 1.0);
            if p.actor {
                ((tw + fs).max(fs * 3.0), th + fs * 3.2)
            } else {
                ((tw + 2.0 * pad).max(fs * 5.0), th + fs * 1.2)
            }
        })
        .collect();
    let mut board = Board::new(columns(seq, m, &boxes), m);
    if let Some(t) = &seq.title {
        let at = pt(board.col(0) + (board.col(n.saturating_sub(1)) - board.col(0)) / 2.0, lh * 0.6);
        let title = Text {
            at,
            lines: vec![t.clone()],
            role: Role::Title,
            anchor: Anchor::Middle,
            size: 1.2,
            bold: true,
            width: 0.0,
        };
        board.over.push(Item::Text(title));
        board.y += lh * 1.6;
    }
    let top_h = boxes.iter().map(|b| b.1).fold(0.0f32, f32::max);
    let top_y = board.y;
    board.y += top_h + fs * 1.2;
    let mut msg_no = 0usize;
    for e in &seq.events {
        match e {
            Event::Message { from, to, label, dotted, tip, both } => {
                board.message(*from, *to, numbered(seq, msg_no, label), *dotted, *tip, *both);
                msg_no = msg_no.saturating_add(1);
            }
            Event::Note { place, label } => board.note(*place, label),
            Event::Open { kind, label } => {
                board.stack.push(OpenBox {
                    kind: kind.clone(),
                    label: label.clone(),
                    top: board.y,
                    sections: Vec::new(),
                    cols: None,
                });
                board.y += lh + fs * 0.8;
            }
            Event::Section { label } => {
                let y = board.y;
                if let Some(o) = board.stack.last_mut() {
                    o.sections.push((y, label.clone()));
                }
                board.y += lh + fs * 0.6;
            }
            Event::Close => board.close(n),
        }
    }
    let bottom_y = board.y + fs * 0.4;
    // Lifelines, behind everything.
    let mut out: Vec<Item> = (0..n)
        .map(|k| {
            let x = board.col(k);
            Item::Line(Line { points: vec![pt(x, top_y + top_h), pt(x, bottom_y)], role: Role::Lifeline, dashed: true })
        })
        .collect();
    out.extend(board.frames);
    // Participants, on top and at the bottom.
    for (k, p) in seq.participants.iter().enumerate() {
        let (w, h) = boxes.get(k).copied().unwrap_or((fs * 5.0, fs * 2.0));
        let x = board.xs.get(k).copied().unwrap_or(0.0);
        for ty in [top_y + top_h - h, bottom_y] {
            out.extend(participant(p, x, ty, w, h, m));
        }
    }
    out.extend(board.items);
    out.extend(board.over);
    Geometry { items: out, ..Geometry::default() }
}

/// Each participant's column (x of its lifeline): neighbours `boxes` wide apart and a little
/// more, then the gaps widened for what lies between them (messages' labels, notes beside a
/// participant or over several), the narrowest spans first.
fn columns(seq: &Sequence, m: &Metrics<'_>, boxes: &[(f32, f32)]) -> Vec<f32> {
    let (fs, n) = (m.fs(), seq.participants.len());
    let pad = fs * 0.9;
    let bw = |k: usize| boxes.get(k).map_or(fs * 5.0, |b| b.0);
    let mut gap: Vec<f32> =
        (0..n.saturating_sub(1)).map(|k| (bw(k) + bw(k.saturating_add(1))) / 2.0 + fs * 2.0).collect();
    let mut needs: Vec<(usize, usize, f32)> = Vec::new();
    let mut msg_no = 0usize;
    for e in &seq.events {
        match e {
            Event::Message { from, to, label, .. } => {
                let (tw, _) = m.text_size(&numbered(seq, msg_no, label), 1.0);
                msg_no = msg_no.saturating_add(1);
                let (a, b) = ((*from).min(*to), (*from).max(*to));
                if a == b {
                    needs.push((a, a.saturating_add(1), tw + fs * 3.0));
                } else {
                    needs.push((a, b, tw + fs * 2.0));
                }
            }
            Event::Note { place, label } => {
                let (tw, _) = m.text_size(label, 1.0);
                let w = tw + 2.0 * pad;
                match place {
                    Place::Left(p) if *p > 0 => needs.push((p.saturating_sub(1), *p, w + fs * 1.5)),
                    Place::Right(p) => needs.push((*p, p.saturating_add(1), w + fs * 1.5)),
                    Place::Over(a, b) if a != b => needs.push((*a, *b, w - fs * 2.0)),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    needs.sort_by_key(|(a, b, _)| b.saturating_sub(*a));
    for (a, b, d) in needs {
        let (a, b) = (a.min(n.saturating_sub(1)), b.min(n.saturating_sub(1)));
        if a >= b {
            continue;
        }
        let have: f32 = (a..b).filter_map(|k| gap.get(k)).sum();
        if have < d
            && let Some(g) = gap.get_mut(b.saturating_sub(1))
        {
            *g += d - have;
        }
    }
    let mut xs = Vec::with_capacity(n);
    let mut x = bw(0) / 2.0;
    for k in 0..n {
        xs.push(x);
        x += gap.get(k).copied().unwrap_or(0.0);
    }
    xs
}

/// The diagram being laid out, row after row: what is drawn under the participants (`items`:
/// messages), the boxes' frames behind them, what goes over everything (labels, notes, tabs),
/// the next row's top `y`, and the boxes still open.
struct Board<'m, 'f> {
    m: &'m Metrics<'f>,
    xs: Vec<f32>,
    y: f32,
    items: Vec<Item>,
    frames: Vec<Item>,
    over: Vec<Item>,
    stack: Vec<OpenBox>,
}

impl<'m, 'f> Board<'m, 'f> {
    fn new(xs: Vec<f32>, m: &'m Metrics<'f>) -> Self {
        Board { m, xs, y: 0.0, items: Vec::new(), frames: Vec::new(), over: Vec::new(), stack: Vec::new() }
    }

    fn col(&self, k: usize) -> f32 {
        self.xs.get(k).copied().unwrap_or(0.0)
    }

    /// The open boxes reach columns `a` to `b`.
    fn touch(&mut self, a: usize, b: usize) {
        for o in &mut self.stack {
            o.cols = Some(match o.cols {
                Some((x0, x1)) => (x0.min(a), x1.max(b)),
                None => (a, b),
            });
        }
    }

    /// A message: an arrow between two lifelines with its label above, or a loop back to the
    /// same one (its label beside).
    fn message(&mut self, from: usize, to: usize, label: Vec<String>, dotted: bool, tip: Tip, both: bool) {
        let fs = self.m.fs();
        let role = if dotted { Role::Dotted } else { Role::Edge };
        let (_, th) = self.m.text_size(&label, 1.0);
        let has_text = label.iter().any(|l| !l.is_empty());
        let th = if has_text { th } else { 0.0 };
        let (xa, xb) = (self.col(from), self.col(to));
        self.touch(from.min(to), from.max(to));
        if from == to {
            self.y += th + fs * 0.2;
            let y = self.y;
            let (x0, x1) = (xa, xa + fs * 2.5);
            let pts = vec![pt(x0, y), pt(x1, y), pt(x1, y + fs * 1.4), pt(x0 + fs * 0.6, y + fs * 1.4)];
            if has_text {
                self.over.push(text(pt(x0 + fs * 0.4, y - th / 2.0 - fs * 0.15), label, role, Anchor::Start));
            }
            self.items.push(Item::Line(Line { points: pts, role, dashed: dotted }));
            self.items.extend(tip_items(pt(x0, y + fs * 1.4), -1.0, tip, fs, role));
            self.y += fs * 1.4 + fs * 1.2;
        } else {
            self.y += th + fs * 0.3;
            let y = self.y;
            let dir = if xb > xa { 1.0 } else { -1.0 };
            let size = if matches!(tip, Tip::Arrow) { fs * 0.65 } else { 0.0 };
            let start = if both { xa + dir * size } else { xa };
            self.items.push(Item::Line(Line {
                points: vec![pt(start, y), pt(xb - dir * size, y)],
                role,
                dashed: dotted,
            }));
            self.items.extend(tip_items(pt(xb, y), dir, tip, fs, role));
            if both {
                self.items.extend(tip_items(pt(xa, y), -dir, tip, fs, role));
            }
            if has_text {
                self.over.push(text(pt((xa + xb) / 2.0, y - th / 2.0 - fs * 0.25), label, role, Anchor::Middle));
            }
            self.y += fs * 1.2;
        }
    }

    /// A note beside a participant or over several.
    fn note(&mut self, place: Place, label: &[String]) {
        let fs = self.m.fs();
        let (tw, th) = self.m.text_size(label, 1.0);
        let pad = fs * 0.9;
        let w = tw + 2.0 * pad;
        let h = th + fs * 0.9;
        let (x0, w) = match place {
            Place::Left(p) => (self.col(p) - fs * 0.6 - w, w),
            Place::Right(p) => (self.col(p) + fs * 0.6, w),
            Place::Over(a, b) => {
                let (l, r) = (self.col(a), self.col(b));
                let w = w.max(r - l + fs * 3.0);
                ((l + r) / 2.0 - w / 2.0, w)
            }
        };
        let cols = match place {
            Place::Left(p) | Place::Right(p) => (p, p),
            Place::Over(a, b) => (a, b),
        };
        self.touch(cols.0, cols.1);
        self.y += fs * 0.3;
        let y = self.y;
        self.over.push(Item::Shape(Shape { x: x0, y, w, h, outline: Outline::Rect { round: 0.0 }, role: Role::Note }));
        self.over.push(text(pt(x0 + w / 2.0, y + h / 2.0), label.to_vec(), Role::Note, Anchor::Middle));
        self.y += h + fs * 0.8;
    }

    /// The innermost open box closes: its frame around the columns it touched (inset by its
    /// depth, wide enough for its tab and label), its tab, its sections' dashed lines.
    fn close(&mut self, n: usize) {
        let (fs, lh) = (self.m.fs(), self.m.line_h());
        let depth = self.stack.len().saturating_sub(1);
        let Some(o) = self.stack.pop() else { return };
        let (a, b) = o.cols.unwrap_or((0, n.saturating_sub(1)));
        let inset = (depth as f32 * fs * 0.5).min(fs * 2.0);
        let mut x0 = self.col(a) - fs * 2.6 + inset;
        let mut x1 = self.col(b) + fs * 2.6 - inset;
        let tab_w = self.m.text_size(std::slice::from_ref(&o.kind), 1.0).0 + fs * 1.4;
        let label_w = self.m.text_size(&[format!("[{}]", o.label)], 1.0).0;
        let need = tab_w + label_w + fs * 1.5;
        if x1 - x0 < need {
            let grow = (need - (x1 - x0)) / 2.0;
            x0 -= grow;
            x1 += grow;
        }
        let bottom = self.y + fs * 0.2;
        self.frames.push(Item::Shape(Shape {
            x: x0,
            y: o.top,
            w: x1 - x0,
            h: bottom - o.top,
            outline: Outline::Rect { round: 0.0 },
            role: Role::Frame,
        }));
        let tab_h = lh + fs * 0.2;
        self.over.push(Item::Shape(Shape {
            x: x0,
            y: o.top,
            w: tab_w,
            h: tab_h,
            outline: Outline::Tab,
            role: Role::Tab,
        }));
        self.over.push(Item::Text(Text {
            at: pt(x0 + tab_w / 2.0 - fs * 0.15, o.top + tab_h / 2.0),
            lines: vec![o.kind.clone()],
            role: Role::Tab,
            anchor: Anchor::Middle,
            size: 1.0,
            bold: true,
            width: 0.0,
        }));
        if !o.label.is_empty() {
            let at = pt((x0 + tab_w + x1) / 2.0, o.top + tab_h / 2.0);
            self.over.push(text(at, vec![format!("[{}]", o.label)], Role::Frame, Anchor::Middle));
        }
        for (sy, label) in &o.sections {
            self.frames.push(Item::Line(Line {
                points: vec![pt(x0, *sy), pt(x1, *sy)],
                role: Role::Lifeline,
                dashed: true,
            }));
            if !label.is_empty() {
                let at = pt((x0 + x1) / 2.0, sy + lh / 2.0 + fs * 0.2);
                self.over.push(text(at, vec![format!("[{label}]")], Role::Frame, Anchor::Middle));
            }
        }
        self.y = bottom + fs * 0.8;
    }
}

/// A participant's box (or an actor's figure) with its name.
fn participant(p: &Participant, cx: f32, y: f32, w: f32, h: f32, m: &Metrics<'_>) -> Vec<Item> {
    let fs = m.fs();
    let text = |at: Point| {
        Item::Text(Text {
            at,
            lines: p.label.clone(),
            role: Role::Actor,
            anchor: Anchor::Middle,
            size: 1.0,
            bold: false,
            width: 0.0,
        })
    };
    if !p.actor {
        return vec![
            Item::Shape(Shape {
                x: cx - w / 2.0,
                y,
                w,
                h,
                outline: Outline::Rect { round: fs * 0.2 },
                role: Role::Actor,
            }),
            text(pt(cx, y + h / 2.0)),
        ];
    }
    // A stick figure: head, body, arms, legs; the name under it.
    let r = fs * 0.45;
    let head = Shape { x: cx - r, y, w: 2.0 * r, h: 2.0 * r, outline: Outline::Circle, role: Role::Actor };
    let neck = y + 2.0 * r;
    let hip = neck + fs * 0.9;
    let foot = hip + fs * 0.8;
    let line = |pts: Vec<Point>| Item::Line(Line { points: pts, role: Role::Edge, dashed: false });
    let (_, th) = m.text_size(&p.label, 1.0);
    vec![
        line(vec![pt(cx, neck), pt(cx, hip)]),
        line(vec![pt(cx - fs * 0.7, neck + fs * 0.35), pt(cx + fs * 0.7, neck + fs * 0.35)]),
        line(vec![pt(cx - fs * 0.6, foot), pt(cx, hip), pt(cx + fs * 0.6, foot)]),
        Item::Shape(head),
        text(pt(cx, foot + fs * 0.2 + th / 2.0)),
    ]
}
