use super::flowchart::{Dir, End, Stroke, Tip};
use super::*;

fn metrics() -> Metrics<'static> {
    static MEASURE: fn(&str) -> f32 = |s| approx_width(s) * 16.0;
    Metrics { font_size: 16.0, line_height: 1.3, measure: &MEASURE }
}

fn flow(src: &str) -> Flowchart {
    match parse(src) {
        Ok(Diagram::Flowchart(f)) => f,
        other => panic!("{other:?}"),
    }
}

fn label(f: &Flowchart, id: &str) -> (Vec<String>, Outline) {
    let n = f.nodes.iter().find(|n| n.id == id).unwrap();
    (n.label.clone(), n.outline)
}

#[test]
fn flowchart_headers_and_directions() {
    assert_eq!(flow("flowchart LR\nA-->B").dir, Dir::LeftRight);
    assert_eq!(flow("graph TD\nA-->B").dir, Dir::TopDown);
    assert_eq!(flow("graph\nA-->B").dir, Dir::TopDown);
    assert_eq!(flow("flowchart BT\nA").dir, Dir::BottomUp);
    assert_eq!(flow("flowchart RL\nA").dir, Dir::RightLeft);
    let e = parse("flowchart XY\nA").unwrap_err();
    assert_eq!(e.line, 1);
}

#[test]
fn node_shapes() {
    let f = flow(
        "flowchart TD\n a[Rect] --> b(Round)\n c([Stadium]) --> d[[Sub]]\n e[(Db)] --> f((Circle))\n \
         g{Decide} --> h{{Hex}}\n i>Flag] --> j[/Lean/]\n k[/Trap\\] --> l(((Double)))\n m[\"quoted [x]\"]",
    );
    assert_eq!(label(&f, "a"), (vec!["Rect".to_string()], Outline::Rect { round: 0.0 }));
    assert_eq!(label(&f, "b").1, Outline::Rect { round: 0.5 });
    assert_eq!(label(&f, "c").1, Outline::Stadium);
    assert_eq!(label(&f, "d").1, Outline::Subroutine);
    assert_eq!(label(&f, "e").1, Outline::Cylinder);
    assert_eq!(label(&f, "f").1, Outline::Circle);
    assert_eq!(label(&f, "g").1, Outline::Diamond);
    assert_eq!(label(&f, "h").1, Outline::Hexagon);
    assert_eq!(label(&f, "i").1, Outline::Flag);
    assert_eq!(label(&f, "j").1, Outline::Lean { right: true });
    assert_eq!(label(&f, "k").1, Outline::Trapezoid { top: false });
    assert_eq!(label(&f, "l").1, Outline::DoubleCircle);
    assert_eq!(label(&f, "m").0, vec!["quoted [x]".to_string()]);
    assert_eq!(f.edges.len(), 6);
}

#[test]
fn edges_strokes_tips_and_labels() {
    let f = flow(
        "graph LR\nA-->B\nA---C\nA-.->D\nA==>E\nA--oF\nA--xG\nA<-->H\nA-->|yes|I\nA-- no -->J\nA-. maybe .->K\n\
         A== sure ==>L\nA~~~M\nA --- |plain| N",
    );
    let e: Vec<(Stroke, Tip, Tip, String)> =
        f.edges.iter().map(|e| (e.stroke, e.start, e.end, e.label.join(" "))).collect();
    use Stroke::*;
    use Tip::{Arrow, Circle, Cross};
    let none = Tip::None;
    assert_eq!(
        e,
        vec![
            (Solid, none, Arrow, String::new()),
            (Solid, none, none, String::new()),
            (Dotted, none, Arrow, String::new()),
            (Thick, none, Arrow, String::new()),
            (Solid, none, Circle, String::new()),
            (Solid, none, Cross, String::new()),
            (Solid, Arrow, Arrow, String::new()),
            (Solid, none, Arrow, "yes".into()),
            (Solid, none, Arrow, "no".into()),
            (Dotted, none, Arrow, "maybe".into()),
            (Thick, none, Arrow, "sure".into()),
            (Invisible, none, none, String::new()),
            (Solid, none, none, "plain".into()),
        ]
    );
}

#[test]
fn chains_ampersands_and_semicolons() {
    let f = flow(
        "flowchart TD\nA --> B --> C\nD & E --> F & G; H --> A\n%% a comment\nclassDef x fill:#f00\nstyle A fill:#f00",
    );
    assert_eq!(f.nodes.len(), 8);
    assert_eq!(f.edges.len(), 2 + 4 + 1);
}

#[test]
fn subgraphs_hold_their_nodes_and_can_be_linked() {
    let f = flow(
        "flowchart TB\nc1-->a2\nsubgraph one\na1-->a2\nend\nsubgraph two [Second one]\nb1-->b2\nsubgraph inner\nz\nend\nend\none --> two",
    );
    let g = |id: &str| f.groups.iter().position(|g| g.id == id).unwrap();
    assert_eq!(f.groups[g("two")].label, vec!["Second one".to_string()]);
    assert_eq!(f.groups[g("inner")].parent, Some(g("two")));
    let node = |id: &str| f.nodes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(node("a1").group, Some(g("one")));
    assert_eq!(node("c1").group, None);
    assert_eq!(node("a2").group, Some(g("one")), "a node first named outside moves into its subgraph");
    assert!(f.nodes.iter().all(|n| n.id != "one"), "a subgraph's name in an edge is the subgraph");
    let last = f.edges.last().unwrap();
    assert_eq!((last.from, last.to), (End::Group(g("one")), End::Group(g("two"))));
    let geo = layout(&Diagram::Flowchart(f), &metrics()).unwrap();
    assert_eq!(geo.items.iter().filter(|i| matches!(i, Item::Shape(s) if s.role == Role::Cluster)).count(), 3);
}

#[test]
fn errors_name_their_line() {
    let cases = [
        ("flowchart TD\nA --> B\nA[unclosed --> C", 3),
        ("flowchart TD\nsubgraph x\nA", 3),
        ("flowchart TD\nend", 2),
        ("flowchart TD\nA -- text B", 2),
        ("flowchart TD\n--> B", 2),
        ("gantt\ntitle x", 1),
        ("", 1),
        ("sequenceDiagram\nA->>B: hi\nloop forever\nA->>B: x", 4),
        ("sequenceDiagram\nnonsense here", 2),
        ("sequenceDiagram\nend", 2),
        ("pie\n\"A\" : x", 2),
        ("pie\n\"A\" : -1", 2),
        ("pie title Nothing", 1),
    ];
    for (src, line) in cases {
        let e = parse(src).map(|_| ()).unwrap_err();
        assert_eq!(e.line, line, "{src:?}: {e}");
        assert!(!e.message.is_empty());
    }
}

/// Boxes of the nodes (and clusters must hold their nodes).
fn node_boxes(g: &Geometry) -> Vec<(f32, f32, f32, f32)> {
    g.items
        .iter()
        .filter_map(|i| match i {
            Item::Shape(s) if s.role == Role::Node => Some((s.x, s.y, s.x + s.w, s.y + s.h)),
            _ => None,
        })
        .collect()
}

fn overlaps(b: &[(f32, f32, f32, f32)]) -> Option<(usize, usize)> {
    for i in 0..b.len() {
        for j in i + 1..b.len() {
            let (a, c) = (b[i], b[j]);
            if a.0 < c.2 - 0.5 && c.0 < a.2 - 0.5 && a.1 < c.3 - 0.5 && c.1 < a.3 - 0.5 {
                return Some((i, j));
            }
        }
    }
    None
}

#[test]
fn simple_graphs_have_no_overlaps_in_every_direction() {
    for dir in ["TD", "BT", "LR", "RL"] {
        let src = format!(
            "flowchart {dir}\nA[Start] --> B{{Is it?}}\nB -->|Yes| C[OK]\nC --> D[Rethink]\nD --> B\nB ---->|No| E[End]\n\
             A --> F((x)) & G[(db)] --> E\nsubgraph S [Group]\nF\nG\nend"
        );
        let g = render(&src, &metrics()).unwrap();
        let boxes = node_boxes(&g);
        assert_eq!(boxes.len(), 7, "{dir}");
        assert_eq!(overlaps(&boxes), None, "{dir}: {boxes:?}");
        // Everything lies inside the picture.
        for b in &boxes {
            assert!(
                b.0 >= 0.0 && b.1 >= 0.0 && b.2 <= g.width && b.3 <= g.height,
                "{dir}: {b:?} in {}x{}",
                g.width,
                g.height
            );
        }
    }
}

#[test]
fn layers_follow_the_direction() {
    let center = |g: &Geometry, label: &str| {
        g.items
            .iter()
            .find_map(|i| match i {
                Item::Text(t) if t.role == Role::Node && t.lines == [label] => Some(t.at),
                _ => None,
            })
            .unwrap()
    };
    let td = render("flowchart TD\nA-->B-->C", &metrics()).unwrap();
    assert!(center(&td, "A").y < center(&td, "B").y && center(&td, "B").y < center(&td, "C").y);
    let lr = render("flowchart LR\nA-->B-->C", &metrics()).unwrap();
    assert!(center(&lr, "A").x < center(&lr, "B").x && center(&lr, "B").x < center(&lr, "C").x);
    let bt = render("flowchart BT\nA-->B", &metrics()).unwrap();
    assert!(center(&bt, "A").y > center(&bt, "B").y);
    let rl = render("flowchart RL\nA-->B", &metrics()).unwrap();
    assert!(center(&rl, "A").x > center(&rl, "B").x);
    // A straight chain is straight.
    assert!((center(&td, "A").x - center(&td, "C").x).abs() < 1.0);
}

#[test]
fn layout_is_deterministic() {
    let src = "flowchart TD\nA-->B & C & D\nB-->E\nC-->E\nD-->F\nE-->F\nF-->A\nsubgraph s\nC\nD\nend";
    let a = render(src, &metrics()).unwrap();
    for _ in 0..5 {
        assert_eq!(render(src, &metrics()).unwrap(), a);
    }
}

#[test]
fn crossings_are_reduced() {
    // Two pairs drawn crossed in the source.
    let g = render("flowchart TD\nA-->D\nB-->C\nA-->C2[C]\nsubgraph x\nend", &metrics()).unwrap();
    assert!(g.width > 0.0);
    let f = flow("flowchart TD\nA-->Y\nB-->X\nA-->Y2\nB-->X2");
    let g = layout(&Diagram::Flowchart(f), &metrics()).unwrap();
    // Lines of A and B don't cross: A's targets are all on one side of B's.
    let at = |label: &str| {
        g.items
            .iter()
            .find_map(|i| match i {
                Item::Text(t) if t.lines == [label] => Some(t.at.x),
                _ => None,
            })
            .unwrap()
    };
    let (a, b) = (at("A"), at("B"));
    let (y, y2, x, x2) = (at("Y"), at("Y2"), at("X"), at("X2"));
    assert_eq!(a < b, y.max(y2) < x.min(x2), "A {a} B {b} Y {y} {y2} X {x} {x2}");
}

#[test]
fn edges_end_on_their_nodes_with_heads() {
    let g = render("flowchart LR\nA-->B\nA---C\nA--oD\nA--xE", &metrics()).unwrap();
    let heads = g.items.iter().filter(|i| matches!(i, Item::Head(_))).count();
    assert_eq!(heads, 2, "an arrow and a circle");
    let lines: Vec<&Line> = g
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Line(l) => Some(l),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 4 + 2, "four edges and a cross's two strokes");
    for l in &lines {
        assert!(l.points.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }
}

#[test]
fn sequence_diagrams() {
    let src = "sequenceDiagram\nautonumber\nparticipant A as Alice\nactor B as Bob\nA->>B: Hello\nB-->>A: Hi\n\
               A-)B: async\nA-xB: lost\nA->>A: think\nNote right of B: a note\nNote over A,B: both\n\
               loop Every minute\nA->B: ping\nend\nalt ok\nB->>A: yes\nelse fail\nB->>A: no\nend\nopt maybe\nA-->B: x\nend\n\
               activate A\nA->>+C: new\nrect rgb(0,0,0)\nC->>-A: back\nend";
    let Ok(Diagram::Sequence(s)) = parse(src) else { panic!() };
    assert_eq!(s.participants.len(), 3);
    assert_eq!(s.participants[0].label, vec!["Alice".to_string()]);
    assert!(s.participants[1].actor);
    assert!(s.autonumber);
    let g = layout(&Diagram::Sequence(s), &metrics()).unwrap();
    let count = |r: Role| g.items.iter().filter(|i| matches!(i, Item::Shape(s) if s.role == r)).count();
    assert_eq!(count(Role::Frame), 4);
    assert_eq!(count(Role::Note), 2);
    assert_eq!(count(Role::Tab), 4);
    assert!(g.items.iter().any(|i| matches!(i, Item::Text(t) if t.lines == ["1. Hello"])));
    assert!(g.items.iter().any(|i| matches!(i, Item::Text(t) if t.lines == ["[fail]"])));
    // Columns in order, far enough apart for their messages.
    let lifelines: Vec<f32> = g
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Line(l) if l.role == Role::Lifeline && l.points.len() == 2 && l.points[0].x == l.points[1].x => {
                Some(l.points[0].x)
            }
            _ => None,
        })
        .collect();
    assert_eq!(lifelines.len(), 3);
    assert!(lifelines.windows(2).all(|w| w[1] - w[0] > 60.0), "{lifelines:?}");
}

#[test]
fn pies() {
    let Ok(Diagram::Pie(p)) = parse("pie showData title Pets\n\"Dogs\" : 386\n\"Cats\" : 85.5\nRats: 15") else {
        panic!()
    };
    assert_eq!(p.title.as_deref(), Some("Pets"));
    assert!(p.show_data);
    assert_eq!(p.slices.len(), 3);
    let g = layout(&Diagram::Pie(p), &metrics()).unwrap();
    let wedges: Vec<(f32, f32)> = g
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Shape(Shape { outline: Outline::Wedge { from, to }, .. }) => Some((*from, *to)),
            _ => None,
        })
        .collect();
    assert_eq!(wedges.len(), 3);
    assert!((wedges[2].1 - std::f32::consts::TAU).abs() < 1e-3);
    assert!(g.items.iter().any(|i| matches!(i, Item::Text(t) if t.lines == ["Dogs [386]"])));
}

#[test]
fn svg_draws_every_item_in_the_looks_colours() {
    let g = render("flowchart LR\nA[a & <b>]-->|go|B((B))\nA-.->C", &metrics()).unwrap();
    let mut look = Look { background: [1, 2, 3, 255], font_family: "Sans".into(), paints: Vec::new() };
    look.paints.push((Role::Node, Paint { fill: [10, 20, 30, 255], ..Paint::default() }));
    let s = svg(&g, &look);
    assert!(s.starts_with("<svg") && s.trim_end().ends_with("</svg>"));
    assert!(s.contains("rgb(1,2,3)") && s.contains("rgb(10,20,30)"));
    assert!(s.contains("a &amp; &lt;b&gt;"), "{s}");
    assert!(s.contains("stroke-dasharray"));
    assert_eq!(s.matches("<text").count(), 4);
}

#[test]
fn fences_are_found() {
    let doc =
        Document::from_text("a\n```mermaid\ngraph TD\nA-->B\n```\n```rust\nfn x\n```\n~~~ Mermaid\npie\n").unwrap();
    let f = fences(&doc);
    assert_eq!(f.len(), 2);
    assert_eq!((f[0].blocks.clone(), f[0].body.clone()), (1..5, 2..4));
    assert_eq!(f[0].source(&doc), "graph TD\nA-->B\n");
    assert_eq!(f[1].blocks, 8..doc.blocks.len(), "an unclosed fence runs to the end");
}

#[test]
fn labels_break_and_decode() {
    assert_eq!(label_lines("\"one<br/>two #quot;x#quot;\""), vec!["one".to_string(), "two \"x\"".to_string()]);
    assert_eq!(label_lines("`**md**`"), vec!["**md**".to_string()]);
    assert!(label_lines(&"x".repeat(5000))[0].chars().count() <= MAX_LABEL_CHARS + 1);
}

/// Hostile sources: never a panic, always a geometry or an error, in bounded time.
#[test]
fn hostile_sources_never_panic() {
    let mut cases: Vec<String> = vec![
        "flowchart".into(),
        "graph TD\n;;;;".into(),
        "graph TD\nA-->A-->A".into(),
        "graph TD\nA((((((((x".into(),
        "graph TD\nA[\"".into(),
        "graph TD\nA-->|".into(),
        "graph TD\nA & & B".into(),
        "graph TD\n<-->".into(),
        "graph TD\nsubgraph\nend\nend".into(),
        "graph TD\nA --> B\n%%{init: {}}%%\nB --> A".into(),
        "sequenceDiagram\nA->>".into(),
        "sequenceDiagram\nNote over : x".into(),
        "sequenceDiagram\nalt\nelse\nelse\nend".into(),
        "sequenceDiagram\nA->>A: \nA->>A:".into(),
        "pie\n:".into(),
        "pie\n\"x\": 1e400".into(),
        "pie\n\"x\": 0".into(),
        "\u{0}\u{1}graph".into(),
        "graph TD\né-->ü\n日本-->語".into(),
        "---\ntitle: x\n---\nflowchart LR\nA-->B".into(),
    ];
    // Deep nesting, long chains, dense graphs, many participants, long lines.
    cases.push(format!("graph TD\n{}{}", "subgraph s\n".repeat(40), "end\n".repeat(40)));
    cases.push(format!("graph TD\n{}", (0..400).map(|i| format!("n{i}")).collect::<Vec<_>>().join("-->")));
    let mut dense = String::from("graph LR\n");
    for i in 0..30 {
        for j in 0..20 {
            dense.push_str(&format!("a{i}-->|l|a{}\n", (i * 7 + j * 3) % 30));
        }
    }
    cases.push(dense);
    cases.push(format!("sequenceDiagram\n{}", (0..100).map(|i| format!("p{i}->>p{}: m\n", i + 1)).collect::<String>()));
    cases.push(format!("graph TD\nA[{}]", "x".repeat(MAX_LINE_CHARS + 1)));
    cases.push("graph TD\n".to_string() + &"A-->B\n".repeat(MAX_LINES));
    cases.push(format!("pie\n{}", (0..100).map(|i| format!("\"s{i}\": {i}\n")).collect::<String>()));
    cases.push(format!("graph TD\n{}", "A".repeat(MAX_SOURCE_BYTES + 1)));
    for src in &cases {
        let started = std::time::Instant::now();
        if let Ok(g) = render(src, &metrics()) {
            assert!(g.width.is_finite() && g.height.is_finite(), "{src:.60}");
            let _ = svg(&g, &Look::default());
        }
        assert!(started.elapsed().as_secs() < 5, "{src:.60} took {:?}", started.elapsed());
    }
    // Junk made of the syntax's own characters.
    let alphabet: Vec<char> = "AB -->=.|[](){}<>ox&;:\"%\n".chars().collect();
    let mut seed = 7u64;
    for _ in 0..400 {
        let mut s = String::from("graph TD\n");
        for _ in 0..60 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            s.push(alphabet[(seed >> 33) as usize % alphabet.len()]);
        }
        let _ = render(&s, &metrics());
        let _ = render(&s.replacen("graph TD", "sequenceDiagram", 1), &metrics());
    }
    // Absurd metrics.
    let nan: fn(&str) -> f32 = |_| f32::NAN;
    assert!(render("graph TD\nA-->B", &Metrics { font_size: 16.0, line_height: 1.3, measure: &nan }).is_ok());
    assert!(render("graph TD\nA-->B", &Metrics { font_size: f32::INFINITY, line_height: 1.3, measure: &nan }).is_err());
}
