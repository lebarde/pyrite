# Theming Pyrite with CSS

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-10-20 · **Change:** minor (G4.6: settings saved in the vault) · **Target:** Obsidian 1.8.10

Pyrite is themed with a subset of CSS. There is no DOM: the painter (the desktop UI, an export,
an agent) describes where it paints as a path of **style nodes** and asks the theme for the
computed style of the last one. Selectors match those paths the way they match HTML elements.
The code is `crates/style` (parser, cascade, cache) and `crates/render` (which nodes a line of
Markdown is made of). The built-in theme, `crates/style/src/default.css`, styles every node and
is the reference for this page.

## The style tree

```
app (:root, .theme-light | .theme-dark)
  toolbar > button (:hover :active :disabled)
  editor
    p, h1…h6, blockquote, li (.ul .ol .task .done), pre (.fence),
    tr (.head .delimiter) > th | td                                 one per line
      strong, em, del, mark, code, a (.wikilink .external .embed)
      span (.marker .tag .math .comment .footnote .url .escape .bullet .checkbox)
    selection, caret
  sidebar > h2, item (.folder .note .action .is-active :hover) > span.hint
  statusbar
  palette > input, item (.is-selected :hover :disabled) > kbd, span.location
```

- A line is one element: `h2` for `## Plan`, `li.task.done` for `- [x] …`, `pre` inside a code
  fence (`pre.fence` for the fence lines), `tr.head` / `tr` for a table's rows (their cells
  are `th` / `td`; the delimiter row is hidden while the table is rendered). The caret's lines
  also have `.is-active`; lines whose Markdown shows (the caret's, every line in Source mode)
  have `.is-source`.
- Inline syntax nests, outermost first: `a > strong > em > del > mark`, then one leaf (`code`,
  `span.tag`…). `**[[Note]]**` is `a.wikilink > strong`.
- `span.marker` is Markdown syntax (`**`, `[[`, `## `). Live Preview hides it except on the
  caret's line; Source mode shows it; Reading view hides it everywhere.

## What CSS is supported

| Area | Supported | Not supported (reported, skipped) |
|---|---|---|
| Selectors | tags, `*`, `.class`, `:root`, `:hover` `:focus` `:active` `:disabled` `:checked`, descendant (` `), child (`>`), lists (`,`) | ids, attributes, `+` `~`, `::pseudo-elements`, other pseudo-classes |
| Cascade | `!important`, specificity, source order, inheritance, `inherit` `initial` `unset` | layers, `@scope` |
| At-rules | `@media (prefers-color-scheme: dark \| light)` | everything else (`@import`, `@font-face`…) |
| Values | custom properties (`--x`) and `var(--x, fallback)`, `#rgb(a)` `#rrggbb(aa)` `rgb()` `hsl()`, 40 colour names, `currentColor`; `px` `em` `rem` `%` `pt` | `calc()`, gradients, images |
| Properties | `color`, `background(-color)`, `font-family` `-size` `-weight` `-style`, `text-decoration(-line)`, `line-height`, `padding*`, `margin*`, `border`, `border-top/right/bottom/left`, `border-width` `-color` `-radius`, `max-width`, `display: none`, `opacity` | the rest |

Order of the cascade: the built-in theme, then the user's theme, then snippets in the order they
were added. `.theme-dark` on the root and `@media (prefers-color-scheme: dark)` both follow
`appearance.setScheme`.

## Commands (desktop, CLI, control channel, MCP)

| Command | What it does |
|---|---|
| `appearance.setScheme` / `appearance.toggleScheme` | light or dark |
| `appearance.setTheme` | a theme from `css` or a `.css` file `path`; no parameter: built-in only |
| `appearance.addSnippet` / `appearance.removeSnippet` | named snippets layered on top |
| `appearance.checkTheme` | the diagnostics of a stylesheet (line and reason), without applying it |
| `appearance.inspect` | the computed style of a path, e.g. `editor > h1 > strong` |
| `appearance.state` | scheme, view mode, theme, snippets |
| `workspace.togglePreviewMode` (`Mod+E`), `workspace.toggleSourceMode`, `workspace.setViewMode` | Reading view, Source mode, Live Preview |
| `document.render` | how lines render: element, runs, style nodes, what shows |

```sh
pyrite-cli run --sample --cmd 'appearance.setTheme={"path":"my-theme.css"}' \
  --cmd 'appearance.inspect={"path":"editor > h1"}'
```

## Saved in the vault

With a vault open, `appearance.setScheme`, `setTheme`, `addSnippet`, `removeSnippet` and
`workspace.setViewMode` save into the vault's hidden settings folder, and `vault.open` loads it:

```
<vault>/.pyrite/appearance.json      {"scheme": "dark", "mode": "livePreview", "theme": "violet", "snippets": ["wide"]}
<vault>/.pyrite/themes/violet.css
<vault>/.pyrite/snippets/wide.css
```

Saving is best effort: a session that may not write there (a confined agent) still changes
the appearance, and the command's result says `"settings": {"saved": false, "reason": …}`.
The one-off toggles (`Mod+E`, Source mode) are not saved. Names become file names (other
characters turn into `-`).

## Not yet

`text-decoration: underline` is drawn at the bottom of the line box, so with a tall
`line-height` it sits low under the text; the built-in theme colours links instead. Fonts are
limited to the bundled families (generic `sans-serif`, `serif`, `monospace` and the families
the desktop registers). Compatibility with themes written for the reference application's DOM
is a non-goal: their selectors target its HTML structure.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-20 | minor | G4.6: appearance saved in `.pyrite/`; tables in the style tree |
| 2026-10-20 | major | First version: CSS subset, style tree, appearance commands |
