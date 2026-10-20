//! How the session looks: light or dark, the editing view (Source, Live Preview, Reading),
//! the theme and CSS snippets. State of the session, not of the document (no undo step), so
//! the CLI, the control channel and MCP see and change it like the desktop does.

use std::sync::{Arc, OnceLock};

use pyrite_render::Mode;
use pyrite_style::{ComputedStyle, DEFAULT_CSS, Diagnostic, Node, Scheme, State, Stylesheet, Theme, parse};

/// Most CSS snippets a session keeps.
pub const MAX_SNIPPETS: usize = 64;

/// The built-in theme, parsed once.
fn builtin() -> Arc<Stylesheet> {
    static SHEET: OnceLock<Arc<Stylesheet>> = OnceLock::new();
    Arc::clone(SHEET.get_or_init(|| Arc::new(parse(DEFAULT_CSS))))
}

/// A named stylesheet the user added: a theme or a snippet.
#[derive(Clone, Debug)]
pub struct Sheet {
    pub name: String,
    pub css: String,
    pub parsed: Arc<Stylesheet>,
}

impl Sheet {
    pub fn new(name: impl Into<String>, css: impl Into<String>) -> Sheet {
        let css = css.into();
        let parsed = Arc::new(parse(&css));
        Sheet { name: name.into(), css, parsed }
    }
}

#[derive(Clone, Debug)]
pub struct Appearance {
    pub scheme: Scheme,
    pub mode: Mode,
    /// The user's theme, layered over the built-in one (`None`: built-in only).
    pub theme: Option<Sheet>,
    /// Snippets, layered last, in order.
    pub snippets: Vec<Sheet>,
    built: Arc<Theme>,
}

impl Default for Appearance {
    fn default() -> Self {
        let mut a = Appearance {
            scheme: Scheme::Light,
            mode: Mode::LivePreview,
            theme: None,
            snippets: Vec::new(),
            built: Arc::new(Theme::default()),
        };
        a.rebuild();
        a
    }
}

impl Appearance {
    /// The theme to paint with (built-in, then the user's theme, then the snippets).
    pub fn theme(&self) -> &Arc<Theme> {
        &self.built
    }

    /// Rebuild the cascade after a change (a new theme version: caches drop their styles).
    pub fn rebuild(&mut self) {
        let mut sheets = vec![("default".to_string(), builtin())];
        if let Some(t) = &self.theme {
            sheets.push((format!("theme:{}", t.name), Arc::clone(&t.parsed)));
        }
        for s in &self.snippets {
            sheets.push((format!("snippet:{}", s.name), Arc::clone(&s.parsed)));
        }
        self.built = Arc::new(Theme::new(sheets, self.scheme));
    }

    /// Diagnostics of the user's stylesheets, labelled with their name.
    pub fn diagnostics(&self) -> Vec<(String, Diagnostic)> {
        self.theme
            .iter()
            .chain(&self.snippets)
            .flat_map(|s| s.parsed.diagnostics.iter().map(move |d| (s.name.clone(), d.clone())))
            .collect()
    }

    /// The computed style of a path written like a selector: `editor > h1 > strong`,
    /// `palette item.is-selected:hover`. The root (`app` with the scheme's class) is added
    /// when the path doesn't start with `app`.
    pub fn inspect(&self, path: &str) -> Result<ComputedStyle, String> {
        let mut owned: Vec<(String, Vec<String>, u8)> = Vec::new();
        for part in path.split(|c: char| c.is_whitespace() || c == '>').filter(|p| !p.is_empty()).take(32) {
            let (head, states) = match part.split_once(':') {
                Some((h, st)) => (h, Some(st)),
                None => (part, None),
            };
            let mut bits = 0u8;
            for st in states.into_iter().flat_map(|st| st.split(':')) {
                bits |= State::from_pseudo(st).ok_or_else(|| format!("unknown state `:{st}`"))?;
            }
            let mut pieces = head.split('.');
            let tag = pieces.next().unwrap_or("").to_ascii_lowercase();
            if tag.is_empty() {
                return Err(format!("`{part}` has no tag"));
            }
            owned.push((tag, pieces.filter(|c| !c.is_empty()).map(str::to_string).collect(), bits));
        }
        if owned.first().is_none_or(|(t, _, _)| t != "app") {
            owned.insert(0, ("app".into(), Vec::new(), 0));
        }
        if let Some((_, classes, _)) = owned.first_mut() {
            classes.push(self.built.scheme_class().to_string());
        }
        let class_refs: Vec<Vec<&str>> = owned.iter().map(|(_, c, _)| c.iter().map(String::as_str).collect()).collect();
        let nodes: Vec<Node<'_>> =
            owned.iter().zip(&class_refs).map(|((tag, _, st), classes)| Node::with(tag, classes).state(*st)).collect();
        Ok(self.built.compute(&nodes))
    }
}

pub fn scheme_name(s: Scheme) -> &'static str {
    match s {
        Scheme::Light => "light",
        Scheme::Dark => "dark",
    }
}
