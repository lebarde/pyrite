//! The feature catalog: the reference application's menu and toolbar features (feature names
//! only, never its wording or assets) mapped to our command ids. `parity()` compares it with the
//! registry; the gap is the work list (`cargo xtask parity` → docs/parity-checklist.md).
//!
//! Fill it from black-box observation of Obsidian 1.8.10 (docs/target-app-parity.md § Method):
//! one line per feature, `Area|Group|Feature|command.id`. Add features as you discover them;
//! a new line without a command lowers the percentage — that is the point: the number is honest.

use serde_json::{Value, json};

use crate::Registry;

/// The parity percentage may never fall below this. Raise it when you close gaps; never lower it.
pub const PARITY_FLOOR: f64 = 100.0;

/// `Area|Group|Feature|command id`
pub const CATALOG: &str = "\
File|Operations|New Note|file.new
File|Operations|Open Note|file.open
File|Operations|Save Note|file.save
File|Operations|Duplicate Note|file.saveAs
File|Operations|Rename File|file.rename
File|Operations|Delete File|file.delete
File|Operations|Reveal in Navigation|file.revealInNavigation
File|Operations|Show in System Explorer|file.showInSystemExplorer
File|Vault|Open Vault|vault.open
File|Vault|Open Another Vault|vault.recent
File|Vault|New Folder|vault.newFolder
File|Vault|Move File|vault.moveFile
File|Operations|Copy Obsidian URL|file.copyUrl
File|Operations|Copy File Path|file.copyPath
File|Export|Export PDF|file.exportPdf
File|Recovery|Open Local History|recovery.list
File|Recovery|Restore Snapshot|recovery.restore
Edit|History|Undo|edit.undo
Edit|History|Redo|edit.redo
Edit|History|Repeat Last Action|edit.repeat
Edit|Clipboard|Cut|edit.cut
Edit|Clipboard|Copy|edit.copy
Edit|Clipboard|Paste|edit.paste
Edit|Selection|Select All|select.all
Format|Inline|Bold|format.bold
Format|Inline|Italic|format.italic
Format|Inline|Strikethrough|format.strikethrough
Format|Inline|Highlight|format.highlight
Format|Inline|Inline Code|format.code
Format|Blocks|Heading|format.heading
Format|Blocks|Code Block|format.codeBlock
Format|Blocks|Blockquote|format.blockquote
Format|Lists|Bulleted List|format.bulletList
Format|Lists|Numbered List|format.numberedList
Format|Lists|Task List|format.taskList
Format|Folding|Toggle Fold|format.toggleFold
Format|Folding|Fold All|format.foldAll
Format|Folding|Unfold All|format.unfoldAll
Links|Creation|Insert Wikilink|link.insertWikilink
Links|Creation|Insert Markdown Link|link.insertMarkdownLink
Links|Creation|Insert Embed|link.insertEmbed
Links|Navigation|Follow Link|link.followLink
Links|Navigation|Open Link in Split|link.openInSplit
Links|Navigation|Show Backlinks|link.showBacklinks
Links|Refactor|Extract Selection to Note|link.extractSelection
Links|Navigation|Unlinked Mentions|link.mentions
Links|Creation|Link Unlinked Mention|link.linkMention
Links|Navigation|Outgoing Links|link.outgoing
Links|Navigation|Page Preview|link.preview
Bookmarks|Edit|Bookmark Current File|bookmark.toggleFile
Bookmarks|Edit|Bookmark Folder|bookmark.addFolder
Bookmarks|Edit|Bookmark Search|bookmark.addSearch
Bookmarks|Edit|Remove, Rename, Reorder Bookmarks|bookmark.remove
Bookmarks|Edit|Bookmark Groups|bookmark.addGroup
Canvas|Board|Card and Arrow Colours|canvas.setColor
Canvas|Board|Edit Arrows|canvas.editArrow
Canvas|Board|Move Several Cards|canvas.moveCards
Graph|View|Graph Forces|graph.setForces
Graph|View|Graph Display|graph.setDisplay
Graph|View|Graph Colour Groups|graph.addGroup
Graph|View|Local Graph in the Sidebar|workspace.showLocalGraph
Edit|Lines|Move Line Up|edit.moveLineUp
Edit|Lines|Move Line Down|edit.moveLineDown
Edit|Selection|Multiple Cursors|select.addCursor
Edit|Selection|Add Cursor Above|select.addCursorAbove
Edit|Selection|Add Cursor Below|select.addCursorBelow
Edit|Selection|Add Next Occurrence|select.addNextOccurrence
Edit|Selection|Drag Selected Text|edit.moveSelection
Bookmarks|Navigation|Show Bookmarks|workspace.showBookmarks
Bookmarks|Navigation|Open Bookmark|bookmark.open
Navigation|Notes|Open Random Note|nav.openRandomNote
Search|Quick Switcher|Open Quick Switcher|nav.quickSwitcher
Search|Vault|Search in Vault|search.global
Search|In File|Find|find.find
Search|In File|Replace|find.replace
Search|Tags|Search Tags|search.tags
Search|Tags|Tags View|workspace.showTags
Search|Vault|Search Pane|workspace.showSearch
View|Sidebars|Outline|workspace.showOutline
Properties|Metadata|File Properties View|workspace.showProperties
File|Attachments|Attach File|file.addAttachment
View|Panes|Split Vertically|workspace.splitVertical
View|Panes|Split Horizontally|workspace.splitHorizontal
View|Panes|Close Active Tab|workspace.closeTab
View|Panes|Next Tab|workspace.nextTab
View|Panes|Previous Tab|workspace.prevTab
View|Sidebars|Toggle Left Sidebar|workspace.toggleLeftSidebar
View|Sidebars|Toggle Right Sidebar|workspace.toggleRightSidebar
View|Modes|Toggle Preview Mode|workspace.togglePreviewMode
View|Modes|Toggle Source Mode|workspace.toggleSourceMode
View|Command Palette|Open Command Palette|workspace.commandPalette
View|Settings|Open Settings|workspace.openSettings
View|Help|Open Help|workspace.openHelp
Graph|Graph View|Open Global Graph|graph.openGlobal
Graph|Graph View|Open Local Graph|graph.openLocal
Graph|Graph View|Animate (time-lapse)|graph.timelapse
Graph|Graph View|Zoom In|graph.zoomIn
Graph|Graph View|Zoom Out|graph.zoomOut
Graph|Canvas|New Canvas|canvas.new
Graph|Canvas|Add Card to Canvas|canvas.addCard
Graph|Canvas|Add Media from Vault|canvas.addMedia
Properties|Metadata|Add Property|props.addProperty
Properties|Metadata|Edit Property|props.editProperty
Properties|Metadata|Remove Property|props.removeProperty
Properties|Tags|Add Tag|props.addTag
Tools|Notes|Word Count|tools.wordCount
Tools|Notes|Insert Template|tools.insertTemplate
Tools|Notes|Open Daily Note|tools.openDailyNote
Tools|Agent|Inspect Agent Control|tools.agentControl
";

/// Catalog entries: (area, group, feature, id).
pub fn entries() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    CATALOG
        .lines()
        .filter_map(|l| {
            let mut it = l.split('|');
            Some((it.next()?, it.next()?, it.next()?, it.next()?))
        })
        .collect()
}

/// Coverage of one area of the catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub name: &'static str,
    pub live: usize,
    pub total: usize,
    /// `Group › Feature (`id`)` for every feature without a command.
    pub missing: Vec<String>,
}

/// Parity summary: per area and overall, with the missing features.
#[derive(Debug, Clone, PartialEq)]
pub struct Parity {
    pub live: usize,
    pub total: usize,
    pub percent: f64,
    pub areas: Vec<Area>,
}

pub fn compute(reg: &Registry) -> Parity {
    let mut areas: Vec<Area> = Vec::new();
    let all = entries();
    for (area, group, feature, id) in &all {
        if !areas.iter().any(|a| a.name == *area) {
            areas.push(Area { name: area, live: 0, total: 0, missing: Vec::new() });
        }
        let Some(a) = areas.iter_mut().find(|a| a.name == *area) else { continue };
        a.total += 1;
        if reg.get(id).is_some() {
            a.live += 1;
        } else {
            a.missing.push(format!("{group} › {feature} (`{id}`)"));
        }
    }
    let live = areas.iter().map(|a| a.live).sum();
    Parity { live, total: all.len(), percent: percent(live, all.len()), areas }
}

/// The summary as JSON (CLI `parity`, control `engine.parity`).
pub fn parity(reg: &Registry) -> Value {
    let p = compute(reg);
    json!({
        "target": "Obsidian 1.8.10",
        "live": p.live,
        "total": p.total,
        "percent": p.percent,
        "areas": p.areas.iter().map(|a| json!({"area": a.name, "live": a.live, "total": a.total, "missing": a.missing})).collect::<Vec<_>>(),
    })
}

fn percent(live: usize, total: usize) -> f64 {
    if total == 0 { 0.0 } else { (live as f64 * 1000.0 / total as f64).round() / 10.0 }
}

/// docs/parity-checklist.md (generated: never edit it by hand).
pub fn markdown(reg: &Registry) -> String {
    let p = compute(reg);
    let mut out = String::from("# Parity checklist\n\n");
    out.push_str("Generated by `cargo xtask parity` from `crates/engine/src/catalog.rs` and the command registry. ");
    out.push_str("Do not edit by hand.\n\n");
    out.push_str(&format!(
        "**{} / {} features of Obsidian 1.8.10 have a command ({}%).**\n\n",
        p.live, p.total, p.percent
    ));
    out.push_str("| Area | Live | Total | % |\n|---|---|---|---|\n");
    for a in &p.areas {
        out.push_str(&format!("| {} | {} | {} | {}% |\n", a.name, a.live, a.total, percent(a.live, a.total)));
    }
    out.push_str("\n## Missing\n\n");
    for a in p.areas.iter().filter(|a| !a.missing.is_empty()) {
        out.push_str(&format!("### {}\n\n", a.name));
        for m in &a.missing {
            out.push_str(&format!("- [ ] {m}\n"));
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_lines_are_well_formed_and_unique() {
        let e = entries();
        assert_eq!(e.len(), CATALOG.lines().count(), "every line has four fields");
        assert!(e.iter().all(|x| x.3.contains('.')));
        let mut keys: Vec<_> = e.iter().map(|x| (x.0, x.1, x.2)).collect();
        keys.sort();
        let n = keys.len();
        keys.dedup();
        assert_eq!(n, keys.len(), "a feature is listed twice");
    }

    #[test]
    fn parity_floor() {
        let pct = compute(&crate::cmd::registry()).percent;
        // The floor only ever rises: raise PARITY_FLOOR when you close gaps.
        assert!(pct >= PARITY_FLOOR, "parity {pct}% fell below the floor {PARITY_FLOOR}%");
    }
}
