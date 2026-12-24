//! The feature catalog: the reference application's menu and toolbar features (feature names
//! only, never its wording or assets) mapped to our command ids. `parity()` compares it with the
//! registry; the gap is the work list (`cargo xtask parity` → docs/parity-checklist.md).
//!
//! Fill it from black-box observation of the target, [`TARGET`] (docs/obsidian-inventory.md
//! § Method): one line per feature, `Area|Group|Feature|command.id`. Add features as you discover
//! them; a new line without a command lowers the percentage — that is the point: the number is
//! honest.

use serde_json::{Value, json};

use crate::Registry;

/// The version of the reference application Pyrite measures itself against. 1.8.10 until the
/// owner moved it on 2026-11-20, accepting the lower percentage that came with it.
pub const TARGET: &str = "Obsidian 1.15.1";

/// The parity percentage may never fall below this. Raise it when you close gaps. It only falls
/// when the owner widens the objectives: on 2026-11-09 (gap #22, a wider catalog), and on
/// 2026-11-20 (the target moved from 1.8.10 to 1.15.1), to this.
pub const PARITY_FLOOR: f64 = 100.0;

/// `Area|Group|Feature|command id`. The rows at the end, from `Highlight Colours` on, came with
/// the move to 1.15.1 (2026-11-20): what Obsidian gained after 1.8.10, and what observing 1.15.1's
/// commands found missing here.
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
File|Recovery|Clear History|recovery.clear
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
Search|Quick Switcher|Show Existing Only|switcher.setExistingOnly
Settings|General|Slow Startup Alert|app.setSlowStartupAlert
Search|Quick Switcher|Show Attachments|switcher.setShowAttachments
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
File|Explorer|Expand All|files.expandAll
File|Explorer|Collapse All|files.collapseAll
File|Explorer|Auto-reveal the Active File|files.setAutoReveal
File|Explorer|Select Several Files|files.select
File|Explorer|Move by Dragging|files.moveDragged
File|Explorer|Open to the Right|file.openToRight
File|Explorer|Open in Default App|file.openInDefaultApp
File|Note Composer|Merge Notes|file.merge
File|Note Composer|Composer Options|composer.setOptions
File|Settings|Excluded Files|files.setExcluded
File|Settings|Deleted Files Location|files.setDeletedLocation
File|Settings|Confirm File Deletion|files.setConfirmDelete
File|Settings|Show All File Types|files.setShowAllTypes
File|Settings|Override Config Folder|files.setConfigFolder
File|Settings|Rebuild Vault Cache|vault.rebuildCache
Edit|Lines|Delete Line|edit.deleteLine
Edit|Lists|Indent List Item|edit.indent
Edit|Lists|Unindent List Item|edit.unindent
Edit|Clipboard|Paste Without Formatting|edit.pastePlain
Edit|Settings|Convert Pasted HTML to Markdown|editor.setConvertHtml
Edit|Settings|Auto-pair Brackets|editor.setAutoPairBrackets
Edit|Settings|Auto-pair Markdown Syntax|editor.setAutoPairMarkdown
Edit|Settings|Smart Lists|editor.setSmartLists
Edit|Settings|Indent Using Tabs|editor.setIndentTabs
Edit|Settings|Indent Visual Width|editor.setIndentWidth
Edit|Settings|Vim Key Bindings|editor.setKeymap
Edit|Settings|Always Focus New Tabs|editor.setFocusNewTabs
Format|Insert|Insert Footnote|format.insertFootnote
Format|Insert|Insert Callout|format.insertCallout
Format|Insert|Insert Math Block|format.insertMath
Format|Insert|Insert Horizontal Rule|format.insertRule
Format|Inline|Toggle Comment|format.toggleComment
Format|Inline|Clear Formatting|format.clear
Links|Navigation|Navigate Back|nav.back
Links|Navigation|Navigate Forward|nav.forward
Links|Creation|Copy Link to Block|link.copyBlockLink
Links|Creation|Copy Link to Heading|link.copyHeadingLink
Links|Suggestions|Block Links While Typing|link.suggestBlocks
Links|Suggestions|Headings of the Whole Vault While Typing|link.suggestVaultHeadings
Links|Settings|New Link Format|files.setNewLinkFormat
Links|Settings|Use Wikilinks|files.setUseWikilinks
Links|Refactor|Rename a Heading and Its Links|link.renameHeading
Links|URI|Open a Note by URI|uri.open
Links|URI|Create a Note by URI|uri.new
Links|URI|Open the Daily Note by URI|uri.daily
Links|URI|Search by URI|uri.search
Links|URI|Allow URI Callbacks|uri.setCallbacks
Canvas|Board|Duplicate Cards|canvas.duplicate
Canvas|Board|Align Cards|canvas.align
Canvas|Board|Distribute and Arrange Cards|canvas.arrange
Canvas|Board|Convert a Card to a File|canvas.convertToFile
Canvas|Board|Swap a Card's File|canvas.swapFile
Canvas|Board|Narrow a Note Card to a Heading or Block|canvas.narrowCard
Canvas|Board|Follow a Connection|canvas.followArrow
Canvas|Board|Group Background Image|canvas.setGroupBackground
Canvas|Board|Snap to Grid and Objects|canvas.setSnap
Canvas|Board|Read-only Board|canvas.setReadOnly
Canvas|Board|Zoom to Selection|canvas.zoomToSelection
Canvas|Board|Jump to a Group|canvas.jumpToGroup
Canvas|Board|Export as PNG|canvas.exportPng
Embeds|Media|Audio Player in a Note|embed.audio
Embeds|Media|Video Player in a Note|embed.video
Embeds|Media|PDF Shown in a Note or Tab|media.goToPage
Embeds|Media|Picture in Its Own Tab|media.open
Embeds|Media|Find in a PDF|media.find
Embeds|Media|Zoom and Rotate a Picture or a PDF|media.rotate
Embeds|Media|Copy a PDF Page's Text|media.copyText
Embeds|Media|PDF Thumbnails and Outline|media.showOutline
Embeds|Media|External Pictures|embed.externalImage
Search|Options|Sort Results|search.setSort
Search|Options|Explain Search Term|search.setExplain
Search|Options|Collapse Results|search.setCollapsed
Search|Options|Show More Context|search.setContext
Search|Options|Copy Search Results|search.copyResults
Search|Options|Search the Selected Text|search.selection
Search|Options|Recent Searches|search.recent
View|Panes|Open in New Window|workspace.openInWindow
View|App|Zoom In|app.zoomIn
View|App|Zoom Out|app.zoomOut
View|App|Reset Zoom|app.zoomReset
View|Editor|Readable Line Length|editor.setReadableLength
View|Editor|Line Numbers|editor.setLineNumbers
View|Editor|Indentation Guides|editor.setIndentGuides
View|Editor|Fold Heading and Indent Settings|editor.setFolding
View|Editor|Right-to-left Text|editor.setRtl
View|Appearance|Show or Configure the Ribbon|appearance.setRibbon
View|Appearance|Window Frame Style|appearance.setFrame
View|Appearance|Translucent Window|appearance.setTranslucent
View|Appearance|Custom App Icon|appearance.setAppIcon
View|Hotkeys|Several Keys per Command|hotkeys.add
View|Settings|Core Plugin Switches|plugins.setCorePlugin
Tools|Notes|Insert Current Date|tools.insertDate
Tools|Notes|Insert Current Time|tools.insertTime
Tools|Notes|New Unique Note|tools.newUniqueNote
Tools|Notes|Unique Note Settings|tools.setUniqueNote
Tools|Daily Notes|Daily Note Settings|tools.setDailyNote
Tools|Daily Notes|Previous Daily Note|tools.previousDailyNote
Tools|Daily Notes|Next Daily Note|tools.nextDailyNote
Tools|Workspaces|Save a Layout|workspaces.save
Tools|Workspaces|Load a Layout|workspaces.load
Tools|Workspaces|Delete a Layout|workspaces.delete
Tools|Slides|Start Presentation|slides.start
Tools|Audio Recorder|Start or Stop Recording|audio.toggleRecording
Tools|Format Converter|Convert Older Formats|tools.convertFormats
Bases|Files|New Base|bases.new
Bases|Files|Open a .base File|bases.open
Bases|Files|Embed a Base in a Note|bases.embed
Bases|Files|Base in a Code Block|bases.renderBlock
Bases|Files|Base in a Canvas Card|canvas.addBase
Bases|Views|Table View|bases.viewTable
Bases|Views|Cards View|bases.viewCards
Bases|Views|List View|bases.viewList
Bases|Views|Kanban View|bases.viewKanban
Bases|Views|Add a View|bases.addView
Bases|Views|Choose the Default View|bases.setDefaultView
Bases|Query|Filters, Global and per View|bases.setFilter
Bases|Query|Formulas|bases.setFormula
Bases|Query|Formula Editor|bases.editFormula
Bases|Query|Property Display Names|bases.setDisplayName
Bases|Query|Choose the Columns|bases.setColumns
Bases|Query|Sort|bases.setSort
Bases|Query|Group By|bases.setGroup
Bases|Query|Group Order and Collapse|bases.setGroupOrder
Bases|Query|Summaries|bases.setSummary
Bases|Query|Result Limit|bases.setLimit
Bases|Query|Search the Results|bases.search
Bases|Editing|Edit a Property in a Cell|bases.editCell
Bases|Editing|Add an Item|bases.addItem
Bases|Editing|Keyboard Navigation and Selection|bases.select
Bases|Editing|Copy and Paste Cells|bases.copyCells
Bases|Editing|Undo and Redo|bases.undo
Bases|Results|Export as CSV|bases.exportCsv
Bases|Results|Copy the Results|bases.copyResults
Bases|Agents|Query a Base|bases.query
Bases|Views|Map View|bases.viewMap
Format|Inline|Highlight Colours|format.highlightColor
Format|Inline|Inline Math|format.inlineMath
Format|Lists|Cycle Bullet and Checkbox|format.cycleList
Format|Folding|Fold More|format.foldMore
Format|Folding|Fold Less|format.foldLess
Edit|Clipboard|Paste a URL over a Selection|edit.paste
Edit|Tables|Duplicate a Row|table.duplicateRow
Edit|Tables|Duplicate a Column|table.duplicateColumn
Edit|Menus|Context Menu at the Caret|editor.contextMenu
Properties|Metadata|Fold the Properties|props.toggleFold
Properties|Metadata|Add an Alias|props.addAlias
Properties|Metadata|Clear the Properties|props.clear
Properties|Metadata|Markdown Links in Properties|props.markdownLinks
Properties|Metadata|Delete a Property Everywhere|props.deleteEverywhere
File|Note Composer|Extract a Heading to a Note|file.extractHeading
File|Operations|Open a File from Outside the Vault|file.openOutside
File|Vault|Show the Trash|files.showTrash
File|Vault|Open the Sandbox Vault|vault.openSandbox
File|Settings|Default File to Open|files.setDefaultFile
File|Settings|Delete a Note's Attachments with It|files.setDeleteAttachments
Links|Navigation|Backlinks at the Foot of the Note|link.setBacklinksInDocument
Links|Page Preview|Require Ctrl to Trigger Page Preview|link.setPreviewModifier
Links|URI|Unique Note by URI|uri.unique
Links|URI|Choose a Vault by URI|uri.chooseVault
Bookmarks|Edit|Bookmark a Heading|bookmark.addHeading
Bookmarks|Edit|Bookmark a Block|bookmark.addBlock
Bookmarks|Edit|Bookmark All Tabs|bookmark.addTabs
Bookmarks|Navigation|Search the Bookmarks|bookmark.search
Canvas|Board|Backlinks from Canvases|canvas.backlinks
Search|Options|Sort by Relevance|search.setSort
Search|Options|Ignore Accents|search.setIgnoreAccents
Embeds|Pictures|Resize a Picture by Dragging|embed.resizeImage
Embeds|Pictures|Copy a Picture|embed.copyImage
Embeds|Pictures|Full-screen Picture Viewer|embed.lightbox
View|Sidebars|Footnotes View|workspace.showFootnotes
View|Panes|Focus a Neighbouring Tab Group|workspace.focusGroup
View|Mobile|Focus on Editor|workspace.focusEditor
View|Mobile|Toggle Keyboard|workspace.toggleKeyboard
View|Panes|Move a Tab to a New Window|workspace.moveToWindow
View|Window|Keep the Window on Top|window.toggleAlwaysOnTop
View|Settings|Default Mode for New Tabs|editor.setDefaultMode
View|Settings|Search the Settings|workspace.searchSettings
View|Appearance|Increase and Decrease Font Size|appearance.stepFontSize
View|Help|Release Notes|app.releaseNotes
View|Help|Debug Information|app.debugInfo
View|App|Reload the App|app.reload
Tools|Notes|Insert a Unique Note Link|tools.insertUniqueLink
Tools|Daily Notes|Daily Note Format Picker|tools.pickDailyFormat
";

/// What the coverage doesn't count: services that wait for the owner's decision, features the
/// owner declined, and any feature Obsidian gains after the target ([`TARGET`]).
/// `Area|Group|Feature|planned command id|since`: the version it came with, `service`, or
/// `declined`. When one gets its command, it moves to [`CATALOG`] or
/// is removed (a test says so). Details: docs/obsidian-inventory.md.
pub const LATER: &str = "\
Services|Owner's Decision|Sync|sync.start|service
Services|Owner's Decision|Publish|publish.start|service
Services|Owner's Decision|Web Viewer|web.open|1.8.3
Services|Owner's Decision|Browse Community Themes|appearance.browseThemes|service
Services|Owner's Decision|Community Plugins|plugins.browse|service
Services|Owner's Decision|Import from Other Apps|tools.import|service
Services|Owner's Decision|Web Clipper|tools.webClipper|service
Services|Owner's Decision|Mobile Apps|app.mobile|service
Services|Owner's Decision|Download a Note's Attachments|file.downloadAttachments|service
Links|Owner's Decision|Append or Prepend under a Heading by URI|uri.appendHeading|declined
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

/// [`LATER`]'s entries: (area, group, feature, planned id, since).
pub fn later() -> Vec<(&'static str, &'static str, &'static str, &'static str, &'static str)> {
    LATER
        .lines()
        .filter_map(|l| {
            let mut it = l.split('|');
            Some((it.next()?, it.next()?, it.next()?, it.next()?, it.next()?))
        })
        .collect()
}

/// Coverage of one area of the catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    /// Its name.
    pub name: &'static str,
    /// Features whose command exists.
    pub live: usize,
    /// Features listed.
    pub total: usize,
    /// `Group › Feature (`id`)` for every feature without a command.
    pub missing: Vec<String>,
}

/// Parity summary: per area and overall, with the missing features.
#[derive(Debug, Clone, PartialEq)]
pub struct Parity {
    /// Features whose command exists.
    pub live: usize,
    /// Features listed.
    pub total: usize,
    /// The first over the second.
    pub percent: f64,
    /// The same, by area.
    pub areas: Vec<Area>,
}

/// How far `reg` covers the catalog. A feature counts when its command is there: what the command is
/// worth, the tests say.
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
        "target": TARGET,
        "live": p.live,
        "total": p.total,
        "percent": p.percent,
        "areas": p.areas.iter().map(|a| json!({"area": a.name, "live": a.live, "total": a.total, "missing": a.missing})).collect::<Vec<_>>(),
        "later": later().iter().map(|(area, group, feature, id, since)| json!({"area": area, "group": group, "feature": feature, "id": id, "since": since})).collect::<Vec<_>>(),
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
    out.push_str(&format!("**{} / {} features of {} have a command ({}%).**\n\n", p.live, p.total, TARGET, p.percent));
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
    out.push_str("## Later\n\n");
    out.push_str("Not counted above: services that wait for the owner, features the owner declined, and what Obsidian gains after the target ");
    out.push_str("([obsidian-inventory.md](obsidian-inventory.md)).\n\n");
    out.push_str("| Area | Group | Feature | Planned id | Since |\n|---|---|---|---|---|\n");
    for (area, group, feature, id, since) in later() {
        out.push_str(&format!("| {area} | {group} | {feature} | `{id}` | {since} |\n"));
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
    fn later_lines_are_well_formed_and_not_built_yet() {
        let later = later();
        assert_eq!(later.len(), LATER.lines().count(), "every line has five fields");
        let registry = crate::cmd::registry();
        for (_, _, feature, id, _) in &later {
            assert!(registry.get(id).is_none(), "{feature} has its command: move it to CATALOG");
        }
        let catalog: Vec<_> = entries().iter().map(|e| e.3).collect();
        assert!(later.iter().all(|e| !catalog.contains(&e.3)), "an id is in both lists");
    }

    #[test]
    fn parity_floor() {
        let pct = compute(&crate::cmd::registry()).percent;
        // A shortfall here is a regression: raise PARITY_FLOOR when you close gaps.
        assert!(pct >= PARITY_FLOOR, "parity {pct}% fell below the floor {PARITY_FLOOR}%");
    }
}
