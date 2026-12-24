//! The graph view's settings, kept with the vault (`.pyrite/options.json`): its forces, how it
//! draws, and its colour groups. A group is a search (the search pane's language) and a colour;
//! a note takes the colour of the first group that finds it.

use serde::{Deserialize, Serialize};

use super::Forces;

/// Most colour groups.
pub const MAX_GROUPS: usize = 32;
/// Longest query kept, in bytes.
pub const MAX_QUERY: usize = 1000;
/// The colours new groups take in turn.
pub const GROUP_COLORS: [&str; 6] = ["#c0623e", "#3e7fbf", "#8b5fbf", "#b8902a", "#3e9f6a", "#c0456e"];

crate::choice! {
    /// How the graph lays the notes out.
    pub enum GraphLayout default Links {
        /// by their links: those linked are drawn together
        Links = "links",
        /// by what they say: a map, whose regions are the vault's subjects
        Subjects = "subjects",
    }
}

/// A search and the colour of the notes it finds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorGroup {
    /// The search, as the search pane takes it.
    pub query: String,
    /// `#rrggbb`.
    pub color: String,
}

/// The ranges of the settings, what a file or a command can't go past: (least, most).
pub const CENTER: (f32, f32) = (0.0, 1.0);
/// How strongly dots push one another away.
pub const REPEL: (f32, f32) = (0.0, 1000.0);
/// How strongly a link pulls.
pub const LINK: (f32, f32) = (0.0, 1.0);
/// How long a link would be, left alone.
pub const DISTANCE: (f32, f32) = (10.0, 500.0);
/// The dots' size, times the theme's.
pub const NODE_SIZE: (f32, f32) = (0.2, 5.0);
/// The links' width, times the theme's.
pub const LINK_WIDTH: (f32, f32) = (0.1, 5.0);
/// How near one must be to read the names: more shows them from farther.
pub const TEXT_FADE: (f32, f32) = (-3.0, 3.0);

/// What the graph view does and shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GraphSettings {
    /// The pull toward the centre.
    pub center: f32,
    /// How hard dots push each other away.
    pub repel: f32,
    /// How hard links pull.
    pub link: f32,
    /// A link's rest length.
    pub distance: f32,
    /// Dots' size, as a multiple of the theme's.
    pub node_size: f32,
    /// Links' thickness, as a multiple of the theme's.
    pub link_width: f32,
    /// Moves the zoom at which labels appear: higher shows them sooner.
    pub text_fade: f32,
    /// Arrows on links, from the note that links to the note linked.
    pub arrows: bool,
    /// How the notes are laid out.
    pub layout: GraphLayout,
    /// The model whose vectors the map is drawn from (`map.setSource`); empty: the notes' own words.
    pub vectors: String,
    /// The colours, the first that fits being taken.
    pub groups: Vec<ColorGroup>,
}

impl Default for GraphSettings {
    fn default() -> Self {
        let f = Forces::default();
        GraphSettings {
            center: f.gravity,
            repel: f.repel,
            link: f.link_strength,
            distance: f.link_distance,
            node_size: 1.0,
            link_width: 1.0,
            text_fade: 0.0,
            arrows: false,
            layout: GraphLayout::default(),
            vectors: String::new(),
            groups: Vec::new(),
        }
    }
}

/// A value in its range; what isn't a number goes back to `default`.
fn within(value: f32, (low, high): (f32, f32), default: f32) -> f32 {
    if value.is_finite() { value.clamp(low, high) } else { default }
}

/// Whether `color` is `#rrggbb`.
pub fn is_color(color: &str) -> bool {
    color.len() == 7 && color.starts_with('#') && color.bytes().skip(1).all(|b| b.is_ascii_hexdigit())
}

impl GraphSettings {
    /// The forces the simulation runs with.
    pub fn forces(&self) -> Forces {
        Forces {
            gravity: self.center,
            repel: self.repel,
            link_strength: self.link,
            link_distance: self.distance,
            ..Forces::default()
        }
    }

    /// The file is the user's to edit: nothing out of range is kept.
    pub fn clamped(mut self) -> GraphSettings {
        let d = GraphSettings::default();
        self.center = within(self.center, CENTER, d.center);
        self.repel = within(self.repel, REPEL, d.repel);
        self.link = within(self.link, LINK, d.link);
        self.distance = within(self.distance, DISTANCE, d.distance);
        self.node_size = within(self.node_size, NODE_SIZE, d.node_size);
        self.link_width = within(self.link_width, LINK_WIDTH, d.link_width);
        self.text_fade = within(self.text_fade, TEXT_FADE, d.text_fade);
        self.groups.retain(|g| is_color(&g.color) && g.query.len() <= MAX_QUERY);
        self.groups.truncate(MAX_GROUPS);
        if self.vectors.len() > MAX_QUERY {
            self.vectors.clear();
        }
        self
    }

    /// A group's colour as red, green, blue.
    pub fn rgb(color: &str) -> Option<[u8; 3]> {
        let byte = |at: usize| u8::from_str_radix(color.get(at..at.saturating_add(2))?, 16).ok();
        is_color(color).then_some(())?;
        Some([byte(1)?, byte(3)?, byte(5)?])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hostile_file_is_brought_back_in_range() {
        let text = r##"{"center": 99, "repel": -5, "distance": 1e30, "nodeSize": 0,
            "groups": [{"query": "a", "color": "red"}, {"query": "b", "color": "#00ff7F"}]}"##;
        let s: GraphSettings = serde_json::from_str(text).unwrap();
        let s = s.clamped();
        assert_eq!((s.center, s.repel, s.distance, s.node_size), (1.0, 0.0, 500.0, 0.2));
        assert_eq!(s.groups.len(), 1, "a colour that isn't one goes");
        assert_eq!(GraphSettings::rgb("#00ff7F"), Some([0, 255, 127]));
        assert_eq!(GraphSettings::rgb("#00ff7"), None);
        assert_eq!(GraphSettings::rgb("#é0ff7"), None);
        let nan = GraphSettings { link: f32::NAN, ..GraphSettings::default() }.clamped();
        assert_eq!(nan.link, GraphSettings::default().link);
    }

    #[test]
    fn the_defaults_are_the_simulations() {
        assert_eq!(GraphSettings::default().forces(), Forces::default());
    }
}
