use super::graph::{Dir, End, Stroke, Tip};
use super::*;

fn metrics() -> Metrics<'static> {
    static MEASURE: fn(&str) -> f32 = |s| approx_width(s) * 16.0;
    Metrics { font_size: 16.0, line_height: 1.3, measure: &MEASURE }
}

fn flow(src: &str) -> Graph {
    match parse(src) {
        Ok(Diagram::Flowchart(f)) => f,
        other => panic!("{other:?}"),
    }
}

fn label(f: &Graph, id: &str) -> (Vec<String>, Outline) {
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
        ("zenuml\ntitle x", 1),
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
        "gantt\nA :".into(),
        "gantt\n:".into(),
        "gantt\nA :a, after a, 1d".into(),
        "gantt\nA : 1e308d".into(),
        "gantt\nA : 99999999999999999d".into(),
        "gantt\ndateFormat\nA :, 1d".into(),
        "gantt\ndateFormat é\nA :é, 1d".into(),
        "gantt\naxisFormat %\nA :2024-01-01, 1d".into(),
        "gantt\nA :0001-01-01, 1d\nB :9999-12-31, 1d".into(),
        "gantt\nexcludes monday tuesday wednesday thursday friday saturday sunday\nA :2024-01-01, 900000d".into(),
        "classDiagram\n<<>>\n<<\nclass\nclass {\n}\n".into(),
        "classDiagram\nA -- A\nA .. A\n\"\" -- \"\"".into(),
        "classDiagram\nclass [\nclass A[\nclass A]\nA : ()\n\" --".into(),
        "classDiagram\nnote for\nnote for \"x\"\nnote".into(),
        "erDiagram\n||--||\nA ||--|| A\né||--||é\n--".into(),
        "erDiagram\nA[\n[B] {\n\"\n}".into(),
        "stateDiagram\n[*] --> [*]".into(),
        "stateDiagram\nstate A {\n--\n--\n}".into(),
        "stateDiagram\nstate {\n}".into(),
        "stateDiagram\nA --> A\nA --> A".into(),
        "stateDiagram\nstate A {\nA --> A\n}".into(),
        "stateDiagram\nnote right of : x".into(),
        "stateDiagram\n<<<<>>\nstate <<\nstate <<>> as {".into(),
        "graph TD\né-->ü\n日本-->語".into(),
        "---\ntitle: x\n---\nflowchart LR\nA-->B".into(),
    ];
    cases.push(format!(
        "gantt\n{}",
        (0..400).map(|i| format!("T{i} :t{i}, after t{}, 1d\n", i + 1)).collect::<String>()
    ));
    cases.push(format!(
        "gantt\n{}",
        (0..250).map(|i| format!("T{i} :t{i}, after t{}, 1d\n", 249 - i)).collect::<String>()
    ));
    cases.push(format!("classDiagram\n{}", (0..400).map(|i| format!("C{i} <|-- C{}\n", i + 1)).collect::<String>()));
    cases.push(format!("classDiagram\nclass A {{\n{}}}", "+member\n".repeat(1000)));
    cases
        .push(format!("erDiagram\n{}", (0..400).map(|i| format!("E{i} ||--o{{ E{} : r\n", i + 1)).collect::<String>()));
    cases.push(format!("stateDiagram\n{}{}", "state s {\n".repeat(40), "}\n".repeat(40)));
    cases.push(format!("stateDiagram\n{}", (0..400).map(|i| format!("state s{i} {{\n--\n")).collect::<String>()));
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
    let alphabet: Vec<char> = "AB -->=.|[](){}<>ox&;:\"%*~é\n".chars().collect();
    let mut seed = 7u64;
    for _ in 0..400 {
        let mut s = String::from("graph TD\n");
        for _ in 0..60 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            s.push(alphabet[(seed >> 33) as usize % alphabet.len()]);
        }
        let _ = render(&s, &metrics());
        let _ = render(&s.replacen("graph TD", "sequenceDiagram", 1), &metrics());
        let _ = render(&s.replacen("graph TD", "stateDiagram", 1), &metrics());
        let _ = render(&s.replacen("graph TD", "classDiagram", 1), &metrics());
        let _ = render(&s.replacen("graph TD", "erDiagram", 1), &metrics());
        let _ = render(&s.replacen("graph TD", "gantt", 1), &metrics());
    }
    // Absurd metrics.
    let nan: fn(&str) -> f32 = |_| f32::NAN;
    assert!(render("graph TD\nA-->B", &Metrics { font_size: 16.0, line_height: 1.3, measure: &nan }).is_ok());
    assert!(render("graph TD\nA-->B", &Metrics { font_size: f32::INFINITY, line_height: 1.3, measure: &nan }).is_err());
}

fn states(src: &str) -> Graph {
    match parse(src) {
        Ok(Diagram::State(g)) => g,
        other => panic!("{other:?}"),
    }
}

fn node_named<'a>(g: &'a Graph, id: &str) -> &'a graph::Node {
    g.nodes.iter().find(|n| n.id == id).unwrap()
}

#[test]
fn states_and_their_transitions() {
    let g = states(
        "stateDiagram-v2\n[*] --> Still\nStill --> Moving : go\nMoving --> Still\nMoving --> [*]\n\
         Still : At rest\nstate \"Long name\" as Crash\nMoving --> Crash",
    );
    assert_eq!(node_named(&g, "Still").label, ["At rest"]);
    assert_eq!(node_named(&g, "Crash").label, ["Long name"]);
    assert_eq!(g.edges.len(), 5);
    assert_eq!(g.edges[1].label, ["go"]);
    assert!(g.edges.iter().all(|e| e.end == Tip::Arrow && e.stroke == Stroke::Solid));
    // One start, one end, drawn as marks without text.
    let marks: Vec<_> = g.nodes.iter().filter(|n| n.label.is_empty()).map(|n| (n.outline, n.role)).collect();
    assert_eq!(marks, [(Outline::Circle, Role::Terminal), (Outline::Bullseye, Role::Node)]);
}

#[test]
fn a_composite_state_is_a_subgraph_with_its_own_start() {
    let g = states(
        "stateDiagram\n[*] --> Busy\nBusy --> [*]\nstate Busy {\n  [*] --> Working\n  state Deep {\n    [*] --> Inner\n  }\n}",
    );
    assert_eq!(g.groups.iter().map(|g| g.id.as_str()).collect::<Vec<_>>(), ["Busy", "Deep"]);
    assert_eq!(g.groups[1].parent, Some(0));
    assert_eq!(node_named(&g, "Working").group, Some(0));
    assert_eq!(node_named(&g, "Inner").group, Some(1));
    // Named before it is declared, it is the box, not a state of its own.
    assert!(!g.nodes.iter().any(|n| n.id == "Busy"));
    assert_eq!(g.edges[0].to, End::Group(0));
    assert_eq!(g.nodes.iter().filter(|n| n.outline == Outline::Circle).count(), 3, "a start per scope");
}

#[test]
fn regions_share_a_composite_state() {
    let g = states("stateDiagram-v2\nstate Active {\n[*] --> A\n--\n[*] --> B\n--\nC\n}\nD");
    assert_eq!(g.groups.len(), 4, "the state and its three regions");
    assert!(g.groups[1..].iter().all(|r| r.parent == Some(0) && r.label.is_empty()));
    let group = |id| node_named(&g, id).group;
    assert_eq!((group("A"), group("B"), group("C"), group("D")), (Some(1), Some(2), Some(3), None));
}

#[test]
fn choices_forks_and_notes() {
    let g = states(
        "stateDiagram-v2\nstate c <<choice>>\nstate f <<fork>>\nstate j <<join>>\ndirection LR\nA --> c\n\
         c --> f\nf --> j\nnote right of A : one line\nnote left of c\n  two\n  lines\nend note",
    );
    assert_eq!(g.dir, Dir::LeftRight);
    assert_eq!(node_named(&g, "c").outline, Outline::Diamond);
    assert_eq!(node_named(&g, "f").role, Role::Terminal);
    assert_eq!(node_named(&g, "j").size, Some((0.4, 4.0)), "bars stand across the flow");
    let notes: Vec<_> = g.nodes.iter().filter(|n| n.role == Role::Note).map(|n| n.label.clone()).collect();
    assert_eq!(notes, [vec!["one line"], vec!["two", "lines"]]);
    assert_eq!(g.edges.iter().filter(|e| e.stroke == Stroke::Dotted).count(), 2);
}

#[test]
fn state_mistakes_say_where() {
    assert_eq!(parse("stateDiagram\nA --> B\n}").unwrap_err().line, 3);
    assert_eq!(parse("stateDiagram\nA --> B\n--").unwrap_err().line, 3);
    assert_eq!(parse("stateDiagram\nstate A {\nB").unwrap_err().line, 3);
    assert_eq!(parse("stateDiagram\nnote left of A\ntext").unwrap_err().line, 3);
    assert_eq!(parse("stateDiagram\n --> B").unwrap_err().line, 2);
}

#[test]
fn a_state_diagram_draws_its_marks_inside_the_ring() {
    let g = render("stateDiagram-v2\n[*] --> A\nA --> [*]", &metrics()).unwrap();
    let terminals = g.items.iter().filter(|i| matches!(i, Item::Shape(s) if s.role == Role::Terminal));
    assert_eq!(terminals.count(), 2, "the start, and the end's dot");
    let ring = g.items.iter().find_map(|i| match i {
        Item::Shape(s) if s.outline == Outline::Bullseye => Some(s),
        _ => None,
    });
    let dot = g.items.iter().rev().find_map(|i| match i {
        Item::Shape(s) if s.role == Role::Terminal => Some(s),
        _ => None,
    });
    let (ring, dot) = (ring.unwrap(), dot.unwrap());
    assert!(dot.w < ring.w && (dot.center().x - ring.center().x).abs() < 0.01);
    assert_eq!(g.items.iter().filter(|i| matches!(i, Item::Text(_))).count(), 1, "only A has a text");
}

fn classes(src: &str) -> Graph {
    match parse(src) {
        Ok(Diagram::Class(g)) => g,
        other => panic!("{other:?}"),
    }
}

fn rows(n: &graph::Node, section: usize) -> Vec<String> {
    n.table.as_ref().unwrap().sections[section].iter().map(|r| r.join(" ")).collect()
}

#[test]
fn classes_hold_their_members() {
    let g = classes(
        "classDiagram\nclass Animal {\n  <<interface>>\n  +int age\n  +eat(food) bool\n  -List~int~ ids\n}\n\
         Animal : +sleep()*\nDuck : swim()\nclass Box~T~[\"A box\"]\nclass Bare",
    );
    let animal = node_named(&g, "Animal");
    assert_eq!(animal.label, ["«interface»", "Animal"]);
    assert_eq!(rows(animal, 0), ["+int age", "-List<int> ids"]);
    assert_eq!(rows(animal, 1), ["+eat(food) : bool", "+sleep()"]);
    assert_eq!(rows(node_named(&g, "Duck"), 1), ["swim()"]);
    assert_eq!(node_named(&g, "Box").label, ["A box"]);
    assert!(node_named(&g, "Bare").table.is_none());
}

#[test]
fn class_relations_read_their_tips_and_multiplicities() {
    let g = classes(
        "classDiagram\nA <|-- B\nC *-- D\nE o-- F\nG --> H\nI -- J\nK ..> L\nM ..|> N\nO .. P\nQ <--> R\n\
         Cust \"1\" --> \"*\" Ticket : buys\nFoo--Boo\nV *--o W",
    );
    let e: Vec<_> = g.edges.iter().map(|e| (e.start, e.end, e.stroke)).collect();
    use Stroke::{Dotted, Solid};
    let none = Tip::None;
    assert_eq!(
        e,
        [
            (Tip::Triangle, none, Solid),
            (Tip::Diamond, none, Solid),
            (Tip::HollowDiamond, none, Solid),
            (none, Tip::Arrow, Solid),
            (none, none, Solid),
            (none, Tip::Arrow, Dotted),
            (none, Tip::Triangle, Dotted),
            (none, none, Dotted),
            (Tip::Arrow, Tip::Arrow, Solid),
            (none, Tip::Arrow, Solid),
            (none, none, Solid),
            (Tip::Diamond, Tip::HollowDiamond, Solid),
        ]
    );
    let buys = &g.edges[9];
    assert_eq!(buys.label, ["buys"]);
    assert_eq!((buys.start_label.as_deref(), buys.end_label.as_deref()), (Some("1"), Some("*")));
    assert!(g.nodes.iter().any(|n| n.id == "Boo"), "the final o of Foo is no aggregation");
}

#[test]
fn namespaces_and_notes_in_a_class_diagram() {
    let g = classes(
        "classDiagram\ndirection RL\nnamespace Shapes {\n  class Square\n  class Circle\n}\nclass Free\nnote \"Alone\"\n\
         note for Free \"About it\"",
    );
    assert_eq!(g.dir, Dir::RightLeft);
    assert_eq!(node_named(&g, "Square").group, Some(0));
    assert_eq!(node_named(&g, "Free").group, None);
    let notes: Vec<_> = g.nodes.iter().filter(|n| n.role == Role::Note).map(|n| n.label.join(" ")).collect();
    assert_eq!(notes, ["Alone", "About it"]);
    assert_eq!(g.edges.len(), 1, "a floating note joins nothing");
}

#[test]
fn class_mistakes_say_where() {
    assert_eq!(parse("classDiagram\nclass A {\n+x").unwrap_err().line, 3);
    assert_eq!(parse("classDiagram\n}").unwrap_err().line, 2);
    assert_eq!(parse("classDiagram\n<|-- B").unwrap_err().line, 2);
    assert_eq!(parse("classDiagram\nnamespace {").unwrap_err().line, 2);
    assert_eq!(parse("classDiagram\nnamespace A {\nnamespace B {").unwrap_err().line, 3);
    assert_eq!(parse("classDiagram\ndirection XX").unwrap_err().line, 2);
}

/// Each text of a table's rows sits inside its box, and the rules span it.
#[test]
fn a_class_is_a_box_of_sections() {
    let g = render("classDiagram\nclass Duck {\n+String beak\n+swim()\n+quack() void\n}", &metrics()).unwrap();
    let boxed = g.items.iter().find_map(|i| match i {
        Item::Shape(s) => Some(s),
        _ => None,
    });
    let s = boxed.unwrap();
    let texts: Vec<_> = g
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(texts.len(), 4);
    assert!(texts[0].bold && texts[0].lines == ["Duck"] && texts[0].anchor == Anchor::Middle);
    for t in &texts[1..] {
        assert_eq!(t.anchor, Anchor::Start);
        assert!(t.at.x >= s.x && t.at.x + t.width <= s.x + s.w, "{t:?} in {s:?}");
        assert!(t.at.y > texts[0].at.y && t.at.y < s.y + s.h, "{t:?} in {s:?}");
    }
    assert!(texts[1].at.y < texts[2].at.y && texts[2].at.y < texts[3].at.y);
    let rules: Vec<_> = g
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Line(l) => Some(l),
            _ => None,
        })
        .collect();
    assert_eq!(rules.len(), 2, "attributes and methods, each under a rule");
    assert!(rules.iter().all(|l| l.points[0].x == s.x && l.points[1].x == s.x + s.w));
}

#[test]
fn hollow_tips_stop_the_line_at_their_base() {
    let g = render("classDiagram\nA <|-- B", &metrics()).unwrap();
    let lines: Vec<_> = g
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Line(l) => Some(l),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 2, "the edge and the triangle");
    let triangle = lines.iter().find(|l| l.points.len() == 4).unwrap();
    assert_eq!(triangle.points[0], triangle.points[3], "closed");
    let edge = lines.iter().find(|l| l.points.len() != 4).unwrap();
    let start = edge.points[0];
    let tip = triangle.points[0];
    assert!(start.y > tip.y + 8.0, "the line starts at the base: {start:?}, the tip is at {tip:?}");
}

#[test]
fn multiplicities_sit_beside_their_ends() {
    let g = render("classDiagram\nA \"1\" --> \"many\" B", &metrics()).unwrap();
    let text = |s: &str| {
        g.items.iter().find_map(|i| match i {
            Item::Text(t) if t.lines == [s] => Some(t.at),
            _ => None,
        })
    };
    let (a, one, many, b) = (text("A").unwrap(), text("1").unwrap(), text("many").unwrap(), text("B").unwrap());
    assert!(a.y < one.y && one.y < many.y && many.y < b.y);
    assert!(one.x != a.x && many.x != a.x, "beside the line, not on it");
}

fn entities(src: &str) -> Graph {
    match parse(src) {
        Ok(Diagram::Er(g)) => g,
        other => panic!("{other:?}"),
    }
}

#[test]
fn entities_and_their_relations() {
    let g = entities(
        "erDiagram\nCUSTOMER ||--o{ ORDER : places\nORDER ||--|{ LINE-ITEM : contains\n\
         CUSTOMER }|..|{ ADDRESS : \"uses for\"\nA |o--o| B\nCUSTOMER {\n  string name PK \"the name\"\n  int id PK, FK\n  float x\n}\n\
         p[Person] {\n  int age\n}\nLONELY",
    );
    let e: Vec<_> = g.edges.iter().map(|e| (e.start, e.end, e.stroke, e.label.join(" "))).collect();
    assert_eq!(e[0], (Tip::One, Tip::ZeroOrMore, Stroke::Solid, "places".to_string()));
    assert_eq!(e[1], (Tip::One, Tip::OneOrMore, Stroke::Solid, "contains".to_string()));
    assert_eq!(e[2], (Tip::OneOrMore, Tip::OneOrMore, Stroke::Dotted, "uses for".to_string()));
    assert_eq!(e[3], (Tip::ZeroOrOne, Tip::ZeroOrOne, Stroke::Solid, String::new()));
    let customer = node_named(&g, "CUSTOMER");
    assert_eq!(
        customer.table.as_ref().unwrap().sections[0],
        [["string", "name", "PK", "the name"], ["int", "id", "PK, FK", ""], ["float", "x", "", ""]]
    );
    assert_eq!(node_named(&g, "p").label, ["Person"]);
    assert!(node_named(&g, "LONELY").table.is_none());
    assert!(node_named(&g, "LINE-ITEM").table.is_none());
}

#[test]
fn entity_mistakes_say_where() {
    assert_eq!(parse("erDiagram\nA {\nint x").unwrap_err().line, 3);
    assert_eq!(parse("erDiagram\nA --> B").unwrap_err().line, 2);
    assert_eq!(parse("erDiagram\nA ||--o{").unwrap_err().line, 2);
    assert_eq!(parse("erDiagram\nCAR 1 to 0+ DRIVER : has").unwrap_err().line, 2);
}

#[test]
fn a_table_aligns_its_columns() {
    let g = render("erDiagram\nA {\nstring name PK\nint i\n}", &metrics()).unwrap();
    let at = |s: &str| {
        g.items.iter().find_map(|i| match i {
            Item::Text(t) if t.lines == [s] => Some(t.at),
            _ => None,
        })
    };
    let (name, i) = (at("name").unwrap(), at("i").unwrap());
    assert_eq!(name.x, i.x, "the names start in the same column");
    assert_eq!(at("string").unwrap().x, at("int").unwrap().x);
}

#[test]
fn crow_s_feet_are_drawn_at_both_ends() {
    let items = |src: &str| render(src, &metrics()).unwrap().items;
    let lines = |src: &str| items(src).iter().filter(|i| matches!(i, Item::Line(_))).count();
    assert_eq!(lines("erDiagram\nA ||--|| B"), 1 + 2 + 2, "two bars at each end");
    assert_eq!(lines("erDiagram\nA }o--o{ B"), 1 + 3 + 3, "two toes and a ring at each end");
    assert_eq!(lines("erDiagram\nA }|--|{ B"), 1 + 3 + 3, "two toes and a bar at each end");
}

/// A label's box hides what is behind it: an end's multiplicity is painted after every box.
#[test]
fn no_label_box_hides_a_multiplicity() {
    let g = render("classDiagram\nZoo \"1\" *-- \"many\" Animal : holds\nZoo o-- Keeper : pays", &metrics()).unwrap();
    let index = |wanted: &str| g.items.iter().position(|i| matches!(i, Item::Text(t) if t.lines == [wanted])).unwrap();
    let last_box = g.items.iter().rposition(|i| matches!(i, Item::Shape(s) if s.role == Role::Label)).unwrap();
    assert!(index("1") > last_box && index("many") > last_box);
}

fn chart(src: &str) -> Gantt {
    match parse(src) {
        Ok(Diagram::Gantt(g)) => g,
        other => panic!("{other:?}"),
    }
}

/// Whole days between a chart's first task's start and each task's start and end.
fn days(c: &Gantt) -> Vec<(i64, i64)> {
    let origin = c.tasks[0].start;
    c.tasks.iter().map(|t| ((t.start - origin) / 86_400, (t.end - origin) / 86_400)).collect()
}

#[test]
fn gantt_tasks_follow_each_other() {
    let c = chart(
        "gantt\ntitle Plan\ndateFormat YYYY-MM-DD\nsection A\nFirst :a1, 2024-01-01, 3d\nSecond :a2, after a1, 2d\n\
         Third : 1w\nsection B\nFourth :2024-01-20, 2024-01-22\nFifth :crit, done, b5, after a1 a2, 1d\nM :milestone, m1, 2024-02-01, 0d",
    );
    assert_eq!(c.title.as_deref(), Some("Plan"));
    assert_eq!(c.sections, ["A", "B"]);
    assert_eq!(days(&c), [(0, 3), (3, 5), (5, 12), (19, 21), (5, 6), (31, 31)]);
    assert_eq!((c.tasks[0].section, c.tasks[3].section), (Some(0), Some(1)));
    let fifth = c.tasks[4].tags;
    assert!(fifth.crit && fifth.done && !fifth.active);
    assert!(c.tasks[5].tags.milestone);
}

#[test]
fn gantt_tasks_may_follow_one_written_later() {
    let c = chart("gantt\nLater :b, after a, 1d\nFirst :a, 2024-03-01, 2d");
    assert_eq!(c.tasks[0].start, c.tasks[1].end);
}

#[test]
fn gantt_formats_and_lengths() {
    let c = chart("gantt\ndateFormat DD/MM/YY HH:mm\nA :01/02/24 08:30, 90m\nB :x, 1.5h");
    let a = &c.tasks[0];
    assert_eq!(a.end - a.start, 5400);
    assert_eq!(c.tasks[1].end - c.tasks[1].start, 5400);
    assert_eq!(c.tasks[1].start, a.end);
}

#[test]
fn excluded_days_lengthen_a_task() {
    // 2024-01-05 is a Friday.
    let c = chart("gantt\nexcludes weekends, 2024-01-09\nA :2024-01-05, 3d");
    assert_eq!(days(&c), [(0, 6)], "Saturday, Sunday and the Tuesday are skipped");
}

#[test]
fn gantt_mistakes_say_where() {
    assert_eq!(parse("gantt\nA :a, after nobody, 1d").unwrap_err().line, 2);
    assert_eq!(parse("gantt\nA :2024-13-01, 1d").unwrap_err().line, 2);
    assert_eq!(parse("gantt\nA :2024-02-30, 1d").unwrap_err().line, 2);
    assert_eq!(parse("gantt\nA :2024-01-01, 3 weeks").unwrap_err().line, 2);
    assert_eq!(parse("gantt\nno colon").unwrap_err().line, 2);
    assert_eq!(parse("gantt\ntitle Empty").unwrap_err().line, 2);
    let cycle = parse("gantt\nA :a, 2024-01-01, 1d\nB :b, after c, 1d\nC :c, after b, 1d").unwrap_err();
    assert_eq!(cycle.line, 3);
}

/// Bars lie along the time axis in proportion, names fit, ticks are dated.
#[test]
fn a_gantt_chart_draws_time_to_scale() {
    let g = render(
        "gantt\naxisFormat %d %b\nsection Work\nLong enough for its name :2024-01-01, 20d\nX :2024-01-21, 10d",
        &metrics(),
    )
    .unwrap();
    let bars: Vec<_> = g
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Shape(s) if matches!(s.role, Role::Slice(_)) => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(bars.len(), 2);
    assert!((bars[0].w / bars[1].w - 2.0).abs() < 0.01, "20 days are twice 10 days");
    assert!((bars[1].x - (bars[0].x + bars[0].w)).abs() < 0.01, "the second starts where the first ends");
    assert!(bars[1].y > bars[0].y, "a row each");
    let name = g.items.iter().find_map(|i| match i {
        Item::Text(t) if t.lines[0].starts_with("Long") => Some(t),
        _ => None,
    });
    let name = name.unwrap();
    assert!(name.at.x - name.width / 2.0 >= bars[0].x && name.at.x + name.width / 2.0 <= bars[0].x + bars[0].w);
    let ticks = g.items.iter().filter(|i| matches!(i, Item::Line(l) if l.role == Role::Lifeline)).count();
    assert!((2..=9).contains(&ticks), "{ticks} ticks");
    assert!(
        g.items
            .iter()
            .any(|i| matches!(i, Item::Text(t) if t.lines[0].ends_with(" Jan") || t.lines[0].ends_with(" Feb")))
    );
}

#[test]
fn tags_choose_a_task_s_colours() {
    let g = render("gantt\nA :crit, 2024-01-01, 1d\nB :done, 1d\nC :milestone, 1d", &metrics()).unwrap();
    let shapes: Vec<_> = g
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Shape(s) => Some((s.role, s.outline)),
            _ => None,
        })
        .collect();
    assert!(shapes.iter().any(|s| s.0 == Role::TaskCrit));
    assert!(shapes.iter().any(|s| s.0 == Role::TaskDone));
    assert!(shapes.iter().any(|s| s.1 == Outline::Diamond));
}

/// The texts of a drawing.
fn texts(g: &Geometry) -> Vec<String> {
    let of = |it: &Item| if let Item::Text(t) = it { Some(t.lines.join(" ")) } else { None };
    g.items.iter().filter_map(of).collect()
}

fn drawn(src: &str) -> Geometry {
    let g = render(src, &metrics()).unwrap_or_else(|e| panic!("{e}: {src}"));
    assert!(g.width > 1.0 && g.height > 1.0, "{src}");
    g
}

/// Where the text `name` was placed.
fn place_of(g: &Geometry, name: &str) -> Point {
    let found = g.items.iter().find_map(|it| match it {
        Item::Text(t) if t.lines.join(" ") == name => Some(t.at),
        _ => None,
    });
    found.unwrap_or_else(|| panic!("no `{name}` in {:?}", texts(g)))
}

#[test]
fn journeys_place_tasks_by_score() {
    let g =
        drawn("journey\ntitle My day\nsection Work\nMake tea: 5: Me, Cat\nDo work: 1: Me\nsection Home\nRest: 3: Me");
    assert!(texts(&g).contains(&"Make tea".to_string()));
    assert!(texts(&g).contains(&"Me, Cat".to_string()));
    assert!(place_of(&g, "5").y < place_of(&g, "3").y && place_of(&g, "3").y < place_of(&g, "1").y, "5 is on top");
    assert!(place_of(&g, "Make tea").x < place_of(&g, "Rest").x);
    assert!(parse("journey\nA: 9: Me").is_err(), "a score goes from 1 to 5");
    assert!(parse("journey\ntitle only").is_err());
}

#[test]
fn timelines_stack_events_under_their_period() {
    let g = drawn(
        "timeline\ntitle History\nsection Early\n2002 : LinkedIn\n2004 : Facebook : Google\n     : Orkut\nsection Late\n2006 : Twitter",
    );
    assert_eq!(place_of(&g, "Facebook").x, place_of(&g, "Orkut").x, "a `:` line adds to the period before");
    assert!(place_of(&g, "Facebook").y < place_of(&g, "Google").y);
    assert!(place_of(&g, "2002").x < place_of(&g, "2006").x);
    assert!(parse("timeline\n: no period").is_err());
}

#[test]
fn mind_maps_read_their_indentation_and_shapes() {
    let src = "mindmap\n  root((Center))\n    A[Square]\n      A1\n      A2\n    B(Round)\n    C))Bang((\n    D{{Hex}}\n    ::icon(fa fa-book)\n";
    let Ok(Diagram::Mindmap(map)) = parse(src) else { panic!() };
    let of = |name: &str| map.topics.iter().find(|t| t.label == [name]).unwrap();
    assert_eq!(of("Center").outline, Outline::Circle);
    assert_eq!(of("Square").outline, Outline::Rect { round: 0.0 });
    assert_eq!(of("Hex").outline, Outline::Hexagon);
    let square = map.topics.iter().position(|t| t.label == ["Square"]);
    assert_eq!(of("A2").parent, square, "children by indentation");
    assert_eq!(of("Round").parent, Some(0));
    let g = drawn(src);
    let center = place_of(&g, "Center").x;
    let sides: Vec<bool> = ["Square", "Round", "Bang", "Hex"].iter().map(|n| place_of(&g, n).x < center).collect();
    assert!(sides.contains(&true) && sides.contains(&false), "branches on both sides: {sides:?}");
    assert!(parse("mindmap\nroot\nsecond root").is_err());
    assert!(parse("mindmap").is_err());
}

#[test]
fn git_graphs_follow_their_branches() {
    let src = "gitGraph\n commit id: \"one\"\n branch dev\n checkout dev\n commit id: \"two\" tag: \"v1\"\n commit type: HIGHLIGHT\n checkout main\n merge dev id: \"three\"\n branch fix order: 1\n commit id: \"four\"\n cherry-pick id: \"two\"";
    let Ok(Diagram::GitGraph(c)) = parse(src) else { panic!() };
    assert_eq!(c.branches.len(), 3);
    assert_eq!(c.commits.len(), 6);
    let merge = c.commits.iter().find(|x| x.id.as_deref() == Some("three")).unwrap();
    assert_eq!((merge.branch, merge.parent, merge.other), (0, Some(0), Some(2)));
    let g = drawn(src);
    assert!(texts(&g).contains(&"v1".to_string()));
    assert!(place_of(&g, "one").x < place_of(&g, "two").x && place_of(&g, "two").x < place_of(&g, "three").x);
    assert_ne!(place_of(&g, "one").y, place_of(&g, "two").y, "a lane each");
    for bad in [
        "gitGraph\ncheckout nowhere",
        "gitGraph\ncommit\nmerge main",
        "gitGraph\nbranch main",
        "gitGraph\ncommit\ncherry-pick id: \"x\"",
        "gitGraph\nnonsense",
        "gitGraph",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn quadrants_place_points_by_their_share() {
    let g = drawn(
        "quadrantChart\ntitle Reach\nx-axis Low --> High\ny-axis Bad --> Good\nquadrant-1 Grow\nquadrant-2 Plan\nquadrant-3 Drop\nquadrant-4 Fix\nA: [0.9, 0.9]\nB: [0.1, 0.2] radius: 12",
    );
    let (a, b) = (place_of(&g, "A"), place_of(&g, "B"));
    assert!(a.x > b.x && a.y < b.y, "right and up");
    assert!(place_of(&g, "Grow").x > place_of(&g, "Plan").x, "quadrant 1 is on the right");
    assert!(place_of(&g, "Plan").y < place_of(&g, "Drop").y);
    assert!(place_of(&g, "Good").y < place_of(&g, "Bad").y);
    assert!(parse("quadrantChart\nA: [2, 0]").is_err());
    assert!(parse("quadrantChart\nnot a point").is_err());
}

#[test]
fn requirement_diagrams_are_graphs() {
    let src = "requirementDiagram\nrequirement test_req {\n id: 1\n text: the test text.\n risk: high\n}\nelement test_entity {\n type: simulation\n}\ntest_entity - satisfies -> test_req\ntest_req <- copies - test_entity";
    let Ok(Diagram::Requirement(f)) = parse(src) else { panic!() };
    assert_eq!(f.nodes.len(), 2);
    let rows = &f.nodes[0].table.as_ref().unwrap().sections[0];
    assert_eq!(rows[0], vec!["id", "1"]);
    assert_eq!(rows[1], vec!["text", "the test text."]);
    assert_eq!((f.edges[0].from, f.edges[0].to), (End::Node(1), End::Node(0)));
    assert_eq!((f.edges[1].from, f.edges[1].to), (End::Node(1), End::Node(0)), "`<-` points back");
    assert_eq!(f.edges[0].label, vec!["«satisfies»"]);
    drawn(src);
    assert!(parse("requirementDiagram\nelement a {\n}\na - x -> b").is_err(), "an unknown box");
    assert!(parse("requirementDiagram\nrequirement a").is_err());
}

#[test]
fn c4_diagrams_are_graphs_with_boundaries() {
    let src = "C4Context\ntitle System of a bank\nEnterprise_Boundary(b0, \"Bank\") {\n Person(alice, \"Alice\", \"A customer, with \\\"accounts\\\"\")\n System_Boundary(b1, \"Core\") {\n  SystemDb(db, \"Ledger\")\n  Container(api, \"API\", \"Rust\", \"Serves apps\")\n }\n}\nSystem_Ext(mail, \"Mail\", \"Sends mail\")\nRel(alice, api, \"Uses\", \"HTTPS\")\nBiRel(api, db, \"Reads\")\nRel_Back(mail, api, \"Sends\")\nUpdateRelStyle(alice, api, $textColor=\"red\")";
    let Ok(Diagram::C4(f, title)) = parse(src) else { panic!() };
    assert_eq!(title.as_deref(), Some("System of a bank"));
    assert_eq!(f.groups.len(), 2);
    assert_eq!(f.groups[1].parent, Some(0));
    let node = |id: &str| f.nodes.iter().find(|n| n.id == id).unwrap();
    assert_eq!(node("alice").group, Some(0));
    assert_eq!(node("db").group, Some(1));
    assert_eq!(node("db").outline, Outline::Cylinder);
    assert_eq!(node("api").label[1], "[Container: Rust]");
    assert_eq!(node("mail").role, Role::Cluster, "external");
    assert_eq!(f.edges[0].label, vec!["Uses", "[HTTPS]"]);
    assert_eq!(f.edges[1].start, Tip::Arrow);
    let mail = f.nodes.iter().position(|n| n.id == "mail").unwrap();
    assert_eq!(f.edges[2].to, End::Node(mail), "Rel_Back turns around");
    assert!(texts(&drawn(src)).contains(&"System of a bank".to_string()));
    assert!(parse("C4Context\nRel(a, b)").is_err());
    assert!(parse("C4Context\ntitle only").is_err());
}

#[test]
fn sankey_flows_go_by_columns() {
    let src = "sankey-beta\nCoal,Power,10\n\"Gas, natural\",Power,5\nPower,Homes,12\nPower,Loss,3\n";
    let Ok(Diagram::Sankey(s)) = parse(src) else { panic!() };
    assert_eq!(s.nodes, vec!["Coal", "Power", "Gas, natural", "Homes", "Loss"]);
    let g = drawn(src);
    let (coal, power, homes) = (place_of(&g, "Coal 10"), place_of(&g, "Power 15"), place_of(&g, "Homes 12"));
    assert!(coal.x < power.x && power.x < homes.x, "{:?}", texts(&g));
    for bad in [
        "sankey-beta\na,b",
        "sankey-beta\na,b,x",
        "sankey-beta\na,b,-1",
        "sankey-beta\na,a,1",
        "sankey-beta\na,b,1\nb,a,1",
        "sankey-beta",
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn xy_charts_draw_bars_and_lines() {
    let src = "xychart-beta\ntitle \"Sales\"\nx-axis \"Month\" [jan, feb, mar]\ny-axis \"Euros\" 0 --> 100\nbar [10, 50, 100]\nline [5, 25, 50]";
    let Ok(Diagram::XyChart(c)) = parse(src) else { panic!() };
    assert_eq!(c.categories, vec!["jan", "feb", "mar"]);
    assert_eq!((c.x_name.as_deref(), c.y_range), (Some("Month"), Some((0.0, 100.0))));
    let g = drawn(src);
    let bars: Vec<f32> = g
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Shape(s) if matches!(s.role, Role::Slice(0)) && matches!(s.outline, Outline::Rect { .. }) => {
                Some(s.h)
            }
            _ => None,
        })
        .collect();
    assert_eq!(bars.len(), 3);
    assert!(bars[0] < bars[1] && bars[1] < bars[2], "{bars:?}");
    assert!((bars[2] / bars[0] - 10.0).abs() < 0.01, "to scale");
    drawn("xychart-beta\nx-axis 0 --> 10\nline [1, 2, 3]");
    drawn("xychart-beta horizontal\nbar [0, 0]");
    for bad in ["xychart-beta", "xychart-beta\nbar [a]", "xychart-beta\nbar 1", "xychart-beta\nnonsense"] {
        assert!(parse(bad).is_err(), "{bad}");
    }
}

/// Huge, tiny or odd inputs never panic in the new layouts.
#[test]
fn hostile_charts_never_panic() {
    let many = |line: &str, n: usize| line.repeat(n);
    let sources = [
        format!("journey\n{}", many("A: 1: B\n", 900)),
        format!("timeline\n{}", many("a : b : c\n", 900)),
        format!("mindmap\nroot\n{}", many(" a\n", 900)),
        format!("mindmap\n{}", (0..250).map(|i| format!("{}x\n", " ".repeat(i))).collect::<String>()),
        format!("gitGraph\n{}", many("commit\n", 900)),
        format!("quadrantChart\n{}", many("A: [1, 1]\n", 900)),
        format!("sankey-beta\n{}", (0..250).map(|i| format!("{i},{},1e300\n", i + 1)).collect::<String>()),
        format!("xychart-beta\ny-axis 1 --> 2\nbar [{}]", vec!["1e308"; 250].join(",")),
        "xychart-beta\ny-axis 5 --> 1\nbar [1]".into(),
        "xychart-beta\nx-axis [".into(),
        "C4Context\nPerson()".into(),
        "C4Context\nSystem_Boundary(\n}\n}\n}".into(),
        "mindmap\né((".into(),
        "gitGraph\ncommit id: \"".into(),
        "requirementDiagram\nrequirement é {\n: \n}".into(),
    ];
    for s in sources {
        let _ = render(&s, &metrics());
    }
}
