//! The blocks of the Admonition plugin, ```` ```ad-note ````: what a vault wrote before Obsidian had
//! callouts. Each shows as the callout it is; its text stays as it is written.

use pyrite_extend::{About, Contributes, Fence, Module, Refused, Sight, Widget};

/// The module.
pub struct Admonition;

impl Module for Admonition {
    fn about(&self) -> About {
        About {
            id: "admonition".into(),
            name: "Admonitions".into(),
            description: "The Admonition plugin's ad-note blocks, shown as callouts".into(),
            on: true,
        }
    }

    fn contributes(&self) -> Contributes {
        Contributes { blocks: vec!["ad-*".into()], ..Contributes::default() }
    }

    fn block(&self, fence: &Fence<'_>, _: &Sight) -> Result<Widget, Refused> {
        let kind = fence.language.strip_prefix("ad-").filter(|k| !k.is_empty());
        Ok(Widget::markdown(callout(kind.unwrap_or("note"), fence.source)))
    }
}

/// The callout an admonition is, in Markdown. Its first lines may say its title and whether it is
/// folded; its icon and its colour are the theme's.
fn callout(kind: &str, source: &str) -> String {
    let (mut title, mut fold) = (None, "");
    let mut lines = source.lines().peekable();
    while let Some(line) = lines.next_if(|l| l.trim().is_empty() || parameter(l).is_some()) {
        match parameter(line) {
            Some(("title", value)) => title = Some(value.to_string()),
            Some(("collapse", "open")) => fold = "+",
            Some(("collapse", "none")) => fold = "",
            Some(("collapse", _)) => fold = "-",
            _ => {}
        }
    }
    let mut out = format!("> [!{kind}]{fold}");
    if let Some(title) = title.filter(|t| !t.is_empty()) {
        out.push_str(&format!(" {title}"));
    }
    for line in lines {
        out.push_str(&format!("\n> {line}"));
    }
    out
}

/// A parameter of the block's first lines.
fn parameter(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once(':')?;
    matches!(name, "title" | "collapse" | "icon" | "color").then_some((name, value.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_admonition_is_a_callout() {
        assert_eq!(
            callout("tip", "title: This is a tip\n\nIts *content*.\n- a"),
            "> [!tip] This is a tip\n> Its *content*.\n> - a"
        );
        assert_eq!(
            callout("bug", "collapse: closed\nwhat: this isn't a parameter"),
            "> [!bug]-\n> what: this isn't a parameter"
        );
        assert_eq!(callout("note", "collapse: open\ntitle:\ntext"), "> [!note]+\n> text");
        assert_eq!(callout("note", ""), "> [!note]");
    }
}
