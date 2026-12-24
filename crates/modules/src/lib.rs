//! L3: Pyrite's own extensions. What people look for in the most installed plugins, written in
//! Rust, in the binary, turned on one by one (Settings › Extensions). Each speaks to Pyrite only
//! through [`pyrite_extend`], as someone else's extension would: this crate can't name the engine.
//!
//! What a vault coming from Obsidian holds comes first (`dataview`, `tasks`, `kanban`, `admonition`): those only show
//! better what is written already, and are on at first. The others are the user's to turn on.

use std::sync::Arc;

use pyrite_extend::Module;

mod actions;
mod admonition;
mod calendar;
mod dataview;
mod homepage;
mod icons;
mod kanban;
mod recent;
mod shared;
mod style_settings;
mod tags;
mod tasks;
mod templater;

/// Every module, on or not.
pub fn all() -> Vec<Arc<dyn Module>> {
    vec![
        Arc::new(dataview::Dataview),
        Arc::new(tasks::Tasks),
        Arc::new(kanban::Kanban),
        Arc::new(admonition::Admonition),
        Arc::new(style_settings::StyleSettings),
        Arc::new(calendar::Calendar),
        Arc::new(homepage::Homepage),
        Arc::new(recent::RecentFiles),
        Arc::new(icons::Icons),
        Arc::new(tags::Tags),
        Arc::new(templater::Templater),
        Arc::new(actions::Actions),
    ]
}
