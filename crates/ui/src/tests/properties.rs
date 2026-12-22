//! A note's properties, in the note and in their panel.

use super::*;

fn note_with_properties(name: &str, body: &str) -> (std::path::PathBuf, Session) {
    let dir = temp_root().join(format!("pyrite-ui-props-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("A.md"), format!("---\n{body}\n---\n# Title\nbody\n")).unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    (dir, s)
}

/// The properties' heading folds them: a click leaves the heading only, another brings them back.
#[test]
fn the_properties_heading_folds_them() {
    let (dir, mut s) = note_with_properties("fold", "done: false");
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    let field = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "done").rect();
    // The heading just above the first property (the side panel may have its own "Properties").
    let heading = |h: &Harness<'static, App>| {
        h.get_all_by_label("Properties")
            .map(|n| n.rect())
            .filter(|r| r.bottom() <= field.top() + 1.0)
            .min_by(|a, b| (field.top() - a.bottom()).total_cmp(&(field.top() - b.bottom())))
            .expect("the heading")
    };
    let at = heading(&h).center();
    click(&mut h, at);
    h.run();
    assert!(h.state().session.tab.props_folded);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::CheckBox, "done").is_none());
    let at = heading(&h).center();
    click(&mut h, at);
    h.run();
    assert!(h.query_by_role_and_label(egui::accesskit::Role::CheckBox, "done").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A right click on a property's ×: it goes from every note that has it.
#[test]
fn a_property_is_removed_from_every_note() {
    let (dir, mut s) = note_with_properties("everywhere", "done: false");
    std::fs::write(dir.join("B.md"), "---\ndone: true\n---\nB").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();
    let field = h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "done").rect();
    let x = h
        .get_all_by_label("×")
        .map(|n| n.rect())
        .find(|r| (r.center().y - field.center().y).abs() < field.height())
        .expect("the property's ×");
    h.hover_at(x.center());
    h.run();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: x.center(),
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    h.run();
    h.get_by_label("Remove from All 2 Notes").click();
    h.run();
    assert!(!h.state().session.tab.doc.frontmatter.contains_key("done"));
    assert!(!std::fs::read_to_string(dir.join("B.md")).unwrap().contains("done"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// On top of the note each property has the field of its type, and each change is a command.
#[test]
fn a_notes_properties_show_on_top_with_the_field_of_their_type() {
    let (dir, mut s) = note_with_properties("note", "done: false\ntags: [one, two]\ndue: 2026-11-05\nlink: \"[[B]]\"");
    std::fs::write(dir.join("B.md"), "text").unwrap();
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": dir.join("A.md").to_str().unwrap()})).unwrap();
    let mut h = harness(s);
    h.run();

    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "done").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.property("done").as_deref(), Some("true"));

    h.get_by_label("× one").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.property("tags").as_deref(), Some("two"));

    // The calendar writes a day of the month shown, in the date's own format.
    h.get_by_label("Open calendar").click();
    h.run();
    h.get_by_label("21").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.property("due").as_deref(), Some("2026-11-21"));
    assert!(h.query_by_label("21").is_none(), "the calendar closed");

    // The type's menu sets it for the vault; the value that no longer fits warns.
    h.get_by_label("Date: due").click();
    h.run();
    h.get_by_label("Text").click();
    h.run();
    let types = &h.state().session.property_types;
    assert_eq!(types.get("due"), Some(&pyrite_engine::properties::PropType::Text));

    // A value that is a link opens its note.
    h.get_by_label("Open link").click();
    h.run();
    assert_eq!(h.state().session.tab.path.as_deref().and_then(|p| p.file_name()?.to_str()), Some("B.md"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The setting hides them, or shows the YAML, which Source mode always does.
#[test]
fn a_notes_properties_can_be_hidden_or_shown_as_yaml() {
    let (dir, s) = note_with_properties("display", "status: draft");
    let mut h = harness(s);
    h.run();
    assert!(h.query_by_label("status").is_some());

    h.state_mut().session.run("props.setDisplay", &json!({"mode": "hidden"})).unwrap();
    h.run();
    assert!(h.query_by_label("status").is_none());

    h.state_mut().session.run("props.setDisplay", &json!({"mode": "source"})).unwrap();
    h.run();
    assert_eq!(h.get_by_role(egui::accesskit::Role::MultilineTextInput).value().as_deref(), Some("status: draft"));
    h.get_by_role(egui::accesskit::Role::MultilineTextInput).focus();
    h.run();
    h.get_by_role(egui::accesskit::Role::MultilineTextInput).type_text("\nmore: 1");
    h.run();
    h.get_by_label("Show File Properties").click();
    h.run();
    assert_eq!(h.state().session.tab.doc.property("more").as_deref(), Some("1"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Owner's bug (2026-11-12): a property's name clicked to rename it kept the keyboard: a click
/// in the note or the title then left the caret in the name field, which asked for the focus
/// again at every frame. It asks once, when it opens.
#[test]
fn a_property_name_being_renamed_lets_the_focus_go() {
    let (dir, s) = note_with_properties("namefocus", "auteur: Moi");
    let mut h = harness(s);
    h.run();
    h.get_by_label("auteur").click();
    h.run();
    h.run();
    let field = h.ctx.memory(|m| m.focused());
    assert!(field.is_some(), "the name field took the keyboard");
    // Elsewhere (the note, the title) takes it.
    let elsewhere = egui::Id::new("elsewhere");
    h.ctx.memory_mut(|m| m.request_focus(elsewhere));
    h.run();
    h.run();
    assert_ne!(h.ctx.memory(|m| m.focused()), field, "the name field let it go");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A property's value written as a Markdown link (Obsidian 1.11) opens its note, as a
/// wikilink does.
#[test]
fn a_markdown_link_in_a_property_opens_its_note() {
    let dir = temp_root().join(format!("pyrite-ui-props-mdlink-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("B.md"), "b").unwrap();
    std::fs::write(dir.join("A.md"), "---\nsee: \"[the other](B.md)\"\n---\nbody\n").unwrap();
    let mut s = Session::new(sample_document());
    s.access = pyrite_engine::FileAccess::Unrestricted;
    s.run("vault.open", &json!({"path": dir.to_str().unwrap()})).unwrap();
    s.run("file.open", &json!({"path": "A.md"})).unwrap();
    let mut h = harness(s);
    h.run();
    h.get_by_label("Open link").click();
    h.run();
    assert_eq!(h.state().session.tab.path.as_deref().and_then(|p| p.file_name()?.to_str()), Some("B.md"));
    let _ = std::fs::remove_dir_all(&dir);
}
