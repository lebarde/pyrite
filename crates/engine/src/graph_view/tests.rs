use pyrite_model::VaultPath;

use super::*;

fn vault() -> LinkGraph {
    let mut g = LinkGraph::new();
    let notes = [
        ("Home.md", "See [[Ideas]], [[work/Plan]] and [[Nowhere]] #start"),
        ("Ideas.md", "Back [[Home]] #start"),
        ("work/Plan.md", "[[work/Tasks]]"),
        ("work/Tasks.md", ""),
        ("Lonely.md", "nothing"),
        ("life/Trip.md", "[[Home]]"),
    ];
    for (p, t) in notes {
        g.index_note(&VaultPath::new(p).unwrap(), t);
    }
    g
}

fn ids(d: &GraphData) -> Vec<&str> {
    let mut v: Vec<&str> = d.nodes.iter().map(|n| n.id.as_str()).collect();
    v.sort();
    v
}

#[test]
fn the_global_graph_has_notes_links_and_unresolved_targets() {
    let d = build(&vault(), &GraphQuery::default());
    assert_eq!(
        ids(&d),
        ["Home.md", "Ideas.md", "Lonely.md", "Nowhere", "life/Trip.md", "work/Plan.md", "work/Tasks.md"]
    );
    // Home–Ideas counts once though both link to each other.
    assert_eq!(d.links.len(), 5);
    let home = d.index_of("Home.md").unwrap();
    assert_eq!(d.nodes[home].degree, 4);
    assert_eq!(d.nodes[d.index_of("Nowhere").unwrap()].kind, NodeKind::Unresolved);
    // Top-level folders in order: life = group 1, work = group 2; the root has none.
    assert_eq!(d.nodes[d.index_of("life/Trip.md").unwrap()].group, 1);
    assert_eq!(d.nodes[d.index_of("work/Plan.md").unwrap()].group, 2);
    assert_eq!(d.nodes[home].group, 0);
}

#[test]
fn filters_tags_orphans_unresolved_and_search() {
    let q = GraphQuery { tags: true, unresolved: false, orphans: false, ..GraphQuery::default() };
    let d = build(&vault(), &q);
    assert!(d.index_of("#start").is_some());
    assert!(d.index_of("Nowhere").is_none());
    assert!(d.index_of("Lonely.md").is_none(), "orphans hidden");
    let tag = d.index_of("#start").unwrap();
    assert_eq!(d.neighbours(tag).count(), 2);
    let q = GraphQuery { search: "WORK".into(), ..GraphQuery::default() };
    assert_eq!(ids(&build(&vault(), &q)), ["work/Plan.md", "work/Tasks.md"]);
}

#[test]
fn a_local_graph_reaches_its_depth() {
    let q = GraphQuery { center: Some("work/Tasks.md".into()), depth: 1, ..GraphQuery::default() };
    assert_eq!(ids(&build(&vault(), &q)), ["work/Plan.md", "work/Tasks.md"]);
    let q = GraphQuery { depth: 2, ..q };
    assert_eq!(ids(&build(&vault(), &q)), ["Home.md", "work/Plan.md", "work/Tasks.md"]);
    let q = GraphQuery { center: Some("Missing.md".into()), ..q };
    assert!(build(&vault(), &q).nodes.is_empty());
}

#[test]
fn the_layout_settles_with_linked_dots_closer_than_strangers() {
    let d = build(&vault(), &GraphQuery::default());
    let mut l = Layout::new(d.nodes.len());
    l.settle(&d, 1000);
    assert!(l.settled());
    let dist = |a: &str, b: &str| {
        let (i, j) = (d.index_of(a).unwrap(), d.index_of(b).unwrap());
        ((l.x[i] - l.x[j]).powi(2) + (l.y[i] - l.y[j]).powi(2)).sqrt()
    };
    assert!(dist("Home.md", "Ideas.md") < dist("Lonely.md", "work/Tasks.md"));
    assert!(dist("Home.md", "Ideas.md") > 5.0, "dots don't collapse");
    // Deterministic: the same graph gives the same picture.
    let mut again = Layout::new(d.nodes.len());
    again.settle(&d, 1000);
    assert_eq!(l.x, again.x);
}

#[test]
fn coincident_dots_and_hostile_forces_stay_finite() {
    let d = build(&vault(), &GraphQuery::default());
    let mut l = Layout::new(d.nodes.len());
    for i in 0..l.len() {
        l.set(i, 5.0, 5.0);
    }
    l.forces = Forces { repel: f32::MAX, link_distance: f32::NAN, link_strength: 9.0, gravity: -3.0, damping: 7.0 };
    for _ in 0..50 {
        l.tick(&d);
    }
    assert!(l.x.iter().chain(&l.y).all(|v| v.is_finite()));
    // Many dots: the quadtree handles them all.
    let big = GraphData {
        ways: Vec::new(),
        nodes: (0..3000)
            .map(|i| GraphNode {
                id: i.to_string(),
                label: String::new(),
                kind: NodeKind::Note,
                group: 0,
                degree: 0,
                color: None,
            })
            .collect(),
        links: Vec::new(),
        truncated: false,
    };
    let mut l = Layout::new(3000);
    l.tick(&big);
    assert!(l.x.iter().all(|v| v.is_finite()));
}

#[test]
fn carrying_a_layout_keeps_the_dots_in_place() {
    let g = vault();
    let d = build(&g, &GraphQuery::default());
    let mut l = Layout::new(d.nodes.len());
    l.settle(&d, 1000);
    let mut g2 = g.clone();
    g2.index_note(&VaultPath::new("New.md").unwrap(), "[[Home]]");
    let d2 = build(&g2, &GraphQuery::default());
    let l2 = Layout::carry(&l, &d, &d2);
    let (i, j) = (d.index_of("Ideas.md").unwrap(), d2.index_of("Ideas.md").unwrap());
    assert_eq!((l.x[i], l.y[i]), (l2.x[j], l2.y[j]));
    assert!(!l2.settled(), "a new dot warms it up");
    let home = d2.index_of("Home.md").unwrap();
    let new = d2.index_of("New.md").unwrap();
    assert!((l2.x[new] - l2.x[home]).abs() < 20.0, "the new dot starts by its neighbour");
}

#[test]
fn the_svg_draws_every_dot_and_line() {
    let d = build(&vault(), &GraphQuery::default());
    let mut l = Layout::new(d.nodes.len());
    l.settle(&d, 400);
    let appearance = crate::appearance::Appearance::default();
    let svg = svg(&d, &l, &graph_look(appearance.theme(), false), Some("Home.md"), 800.0);
    assert!(svg.starts_with("<svg"));
    assert_eq!(svg.matches("<circle").count(), d.nodes.len());
    assert_eq!(svg.matches("<line").count(), d.links.len());
    assert!(svg.contains(">work/Plan.md</title>"));
}

/// The `graph.*` commands on a vault on disk (command modules never touch files themselves).
mod commands {
    use serde_json::json;

    use crate::{Session, model};

    fn vault(name: &str) -> (std::path::PathBuf, Session) {
        let dir = std::env::temp_dir().join(format!("pyrite-graph-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("work")).unwrap();
        std::fs::write(dir.join("Home.md"), "Go to [[Plan]] and [[Ghost]]\n#hub\n").unwrap();
        std::fs::write(dir.join("work/Plan.md"), "Back [[Home]]\n").unwrap();
        std::fs::write(dir.join("Alone.md"), "nothing\n").unwrap();
        let mut s = Session::new(model::Document::new());
        s.run("vault.open", &json!({"path": dir})).unwrap();
        (dir, s)
    }

    #[test]
    fn the_graph_view_opens_with_its_filters_and_closes() {
        let (dir, mut s) = vault("view");
        assert!(s.run("graph.close", &json!({})).is_err(), "nothing to close");
        let r = s.run("graph.openGlobal", &json!({})).unwrap();
        assert_eq!((r["nodes"].as_u64(), r["links"].as_u64()), (Some(4), Some(2)));
        let r = s.run("graph.openGlobal", &json!({"tags": true, "orphans": false})).unwrap();
        assert_eq!(r["nodes"], 4, "the tag joins, the orphan leaves");
        // Filters stay; a local graph needs an open note.
        assert!(s.run("graph.openLocal", &json!({})).is_err());
        s.run("file.open", &json!({"path": dir.join("work/Plan.md")})).unwrap();
        let r = s.run("graph.openLocal", &json!({"depth": 1})).unwrap();
        assert_eq!(r["view"]["query"]["tags"], true);
        assert_eq!(r["nodes"], 2, "Plan and Home");
        assert!(s.run("graph.openLocal", &json!({"depth": 9})).is_err());
        s.run("graph.close", &json!({})).unwrap();
        assert!(s.tab.graph_view.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn agents_get_the_laid_out_graph_and_an_svg() {
        let (dir, mut s) = vault("data");
        let r = s.run("graph.data", &json!({"note": "Plan", "depth": 2})).unwrap();
        let ids: Vec<&str> = r["nodes"].as_array().unwrap().iter().filter_map(|n| n["id"].as_str()).collect();
        assert_eq!(ids, ["Home.md", "work/Plan.md", "Ghost"]);
        assert!(r["nodes"][0]["x"].is_number());
        let r = s.run("graph.data", &json!({"layout": false})).unwrap();
        assert!(r["nodes"][0].get("x").is_none());
        assert!(s.run("graph.data", &json!({"note": "Nope"})).is_err());

        let r = s.run("graph.exportSvg", &json!({"path": "graph.svg", "width": 600})).unwrap();
        let svg = std::fs::read_to_string(dir.join("graph.svg")).unwrap();
        assert!(svg.starts_with("<svg") && svg.contains("<circle"), "{r}");
        assert!(s.run("graph.exportSvg", &json!({"path": "../out.svg"})).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
