# Theming Pyrite with CSS

> **Last reviewed:** 2026-10-20 · **Last updated:** 2026-12-24 · **Change:** minor (the map of subjects: region, question, graph.is-map; the extensions) · **Target:** Obsidian 1.8.10

Pyrite is themed with a subset of CSS. There is no DOM: the painter (the desktop UI, an export,
an agent) describes where it paints as a path of **style nodes** and asks the theme for the
computed style of the last one. Selectors match those paths the way they match HTML elements.
The code is `crates/style` (parser, properties, cascade, vocabulary) and `crates/render`
(which nodes a line of Markdown is made of). The built-in theme,
`crates/style/src/default.css`, styles every node.

The subset is meant to be **coherent**: what it accepts behaves as in a browser, on every node,
and what it doesn't accept is reported, never silently half-applied. The few deliberate
differences are listed [below](#differences-from-a-browser).

## The style tree

`appearance.vocabulary` lists it (with each node's classes, states and parents); this is the
summary:

```
app (:root, .theme-light | .theme-dark | .is-mobile on a touch screen)
  titlebar > button (.is-active .close :hover :active :disabled)  the window's top bar
  toolbar > button (:hover :active :disabled)                     the ribbon, at the left
  formatbar (.top .bottom) > button (:hover :active :disabled)    Markdown buttons in the note's frame
  tabbar > tab (.is-active :hover) > button, tabbar > button       the tabs, a tab's ×, New Tab
  sidebar (.explorer | .backlinks) > h2, input (:focus), button (.is-active :hover),
                                    item (.folder .note .action .section .is-active :hover) > span.hint
  statusbar > kbd, span.hint                                      shortcut hints: their keys, what they do
  notice                                                          a message a moment over the top (a phone's toast)
  navbar (.floating .docked) > button (:hover :active :disabled)  a phone's navigation: a pill over the note, or a bar
  canvas > card (.text .file .link .group .color-1….color-6 .is-selected :hover), arrow (.is-selected)
                                                                  a canvas board
  graph (.is-map) > link (.is-active), node (.is-active .unresolved .tag .group-1….group-6 :hover),
                    region (.hue-1….hue-8 .part), question        the graph view, and its map
  palette > input, item (.is-selected :hover :disabled) > kbd, span.location, span.match
  popover                                                         a link's page preview
  editor > span.misspelled                                       the wavy line under a misspelled word
  editor > span.indent-guide                                     the vertical lines marking indent levels
  editor > span.line-number                                      a line's number in the margin
  switch (.is-enabled :hover)                                     an on/off setting: its track, its knob
  menu (.sheet) > item (.title .detail .danger :hover :disabled)  a context menu: icon and label
  editor > item (.action :hover), span.hint                       an empty tab: what to do
  editor > properties, sidebar > properties > span.property-key, pill   a note's properties
  editor
    p (.footnote-def), h1…h6, blockquote (.callout .callout-title .callout-<type> .is-last), li (.ul .ol .task .done), pre (.fence .is-first .is-last),
    tr (.head .delimiter) > th | td, div (.math-block)              one per line
      strong, em, del, mark, code, a (.wikilink .external .embed)
      span (.marker .tag .math .math-inline .comment .footnote .url .escape .bullet .checkbox
            .callout-icon .callout-fold .footnote-backref)
      span.math-error                                             in rendered math: what Pyrite can't lay out
      span (.code-keyword .code-string .code-comment .code-number .code-literal
            .code-type .code-function .code-variable .code-property)  a token in a code block
      ::selection
      span (.field-key .field-value .date .overdue .detail)         what an extension dresses in a line: a field, a date
      widget (in a side panel too)                                  what an extension draws
        th, td, li (.done), a (.from), button (.is-active :hover), hr
        pill > span.field-key, progress > span.bar
        cell (.is-selected .is-current .faint .strong :hover) > span.dot   a day of a calendar
        lane, card (.is-selected :hover)                            a board
        span (.faint .strong .error)
    hr.footnotes                                                    Reading view: the rule above the gathered footnotes
    figure (.image .note .missing)                                  an embed: picture, note, missing
    div.mermaid (.error)                                            a diagram in place of its code block
      shape (.node .cluster .actor .note .frame .tab .label .slice-1….slice-6)
      edge (.dotted .thick .lifeline)
```

- A callout's lines (`> [!type]`) are `blockquote.callout` with their type's class
  (`.callout-note`, `.callout-warning`…), the first also `.callout-title`; the built-in theme
  sets `--callout-color` per type class and draws the box from it.
  Rendered, a title starts with its type's icon (`span.callout-icon`, drawn in code in the
  span's colour, `--callout-color` in the built-in theme) and a foldable one (`[!type]-`,
  `[!type]+`) ends with its chevron (`span.callout-fold`); a callout showing folded has
  `.is-folded` on its title line.
- A line of a fenced code block in a language Pyrite knows (Rust, C/C++, Java/Kotlin/C#,
  JavaScript/TypeScript, Go, Swift, Python, Ruby, Lua, shells, PowerShell, JSON, YAML, TOML,
  CSS, SQL, HTML/XML) is cut into tokens, each a `span.code-*` coloured by `--code-*`; other
  languages stay plain.
- Math: `$…$` is `span.math` (its TeX, as typed) where its syntax shows, and `span.math-inline`
  where it is rendered; a `$$` block's lines are `div.math-block` (rendered: the formula,
  centred on its first line, the others hidden; `.is-source` while edited). Rendered math takes
  its colour (`--math-color`) and size from those nodes (`font-size: 1.1em` / `1.15em` in the
  built-in theme); its glyphs are always STIX Two Math, bundled. A command Pyrite can't lay out
  shows as its source in `span.math-error` (`--text-error`).
- A footnote reference `[^1]` shows its label in a raised `span.footnote`
  (`vertical-align: super`); a definition line `[^1]: …` is a `p.footnote-def`. Reading view
  shows numbers in the order of first reference and gathers the definitions at the end,
  under an `hr.footnotes` (its top border is the rule), each ending with a way back
  (`span.footnote-backref`, an icon in the span's colour).
- A ```` ```mermaid ```` fence shown as its diagram is a `div.mermaid` box (its font, size and
  colour are the diagram's text: titles, legends); `div.mermaid.error` holds the reason a
  diagram can't be drawn. Inside, every `shape` is filled with its `background`, outlined with
  its top `border` and writes its text in its `color`: `.node` (a flowchart's node),
  `.cluster` (a subgraph), `.actor` (a participant), `.note`, `.frame` and `.tab` (a `loop`/
  `alt` box and its name), `.label` (an edge's label), `.terminal` (a state diagram's start, end and forks), `.done`, `.crit` and `.band` (a Gantt chart's finished and critical tasks, and its sections), `.slice-1`…`.slice-6` (a pie's slices,
  from `--graph-1`…`--graph-6`). Every `edge` is drawn with its top border's width and colour,
  its label in its `color`: plain, `.dotted`, `.thick`, `.lifeline` (a participant's line, a
  box's dividers). The built-in theme builds them from `--mermaid-node-background`,
  `--mermaid-node-border`, `--mermaid-line-color`, `--mermaid-cluster-background` and
  `--mermaid-note-background`; the same nodes colour `document.exportMermaid`'s SVG. Mermaid's
  own `classDef`/`style` lines are ignored: the theme colours diagrams.
- The graph view is drawn from `graph` (background; its colour, font and size are the labels'),
  `node` (a dot: `background` fills it, `border` rings it, `padding` is its radius, which
  grows with its links) and `link` (a line: its border's width and colour). Notes in a
  top-level folder get `.group-1` to `.group-6` (one per folder, in order), coloured by
  `--graph-1` to `--graph-6`; the same nodes colour `graph.exportSvg`.
- Laid out by subject, the graph is `graph.is-map`, its background the sea (`--map-sea`). Each region is a
  `region` of one of eight hues, never that of its neighbours if it can be helped: `background` is its land, its top
  `border` its coast (whose colour its notes' dots have), `color` and the font its name's; `.part` is
  the name of a smaller subject in it. The built-in theme mixes them from `--graph-1` to
  `--graph-8`. `question` is what was asked of the map: `background` the middle of a disc that
  fades out, `border` the ring around its place and around the notes that answer.
- A context menu is `menu`; each row is an `item` with its command's icon (drawn in the row's
  colour), `.title` for the heading (what the menu acts on), `.detail` for a line about it (a
  file's dates), `.danger` for what deletes (`--text-error`), `:disabled` for a command that
  can't run now. On a narrow window a menu is `menu.sheet`: it rises from the foot of the
  window, across it; a submenu takes its place, its `.title` row (‹ and its name) leading back.
- A line is one element: `h2` for `## Plan`, `li.task.done` for `- [x] …`, `pre` inside a code
  fence (`pre.fence` for the fence lines), `tr.head` / `tr` for a table's rows (their cells
  are `th` / `td`; the delimiter row is hidden while the table is rendered). The caret's lines
  also have `.is-active`; lines whose Markdown shows (the caret's, every line in Source mode)
  have `.is-source`; a folded heading has `.is-folded`.
- Inline syntax nests, outermost first: `a > strong > em > del > mark`, then one leaf (`code`,
  `span.tag`…). `**[[Note]]**` is `a.wikilink > strong`.
- `span.marker` is Markdown syntax (`**`, `[[`, `## `). Live Preview hides it except on the
  caret's line; Source mode shows it; Reading view hides it everywhere.
- `::selection` is the selected text of a line: `::selection` for all, `h1::selection` for
  headings.
- A selector naming anything else (`h7`, `li.urgent`, `sidebar:checked`) can never match: it is
  kept but reported as a **warning**. Tests check that the renderer and the UI only paint
  nodes of this vocabulary.

- `body` is the root (`app`), as themes and snippets written for a page say it; the style settings (Settings › Extensions) put their classes on it.

## Variables

Themes usually change only these. They come in tiers: the palette, what is derived from it,
then per element. `appearance.vocabulary {"part": "variables"}` lists them.

| Tier | Variables |
|---|---|
| Palette | `--accent`, `--background`, `--background-secondary`, `--text`, `--text-muted`, `--text-faint`, `--text-on-accent`, `--text-error` (Delete in a menu) |
| Derived (from the palette, with `color-mix()`) | `--background-hover`, `--background-code`, `--border`, `--selection`, `--active`, `--highlight`, `--link`, `--math-color` |
| Type and metrics | `--font-interface`, `--font-text`, `--font-monospace`, `--font-size`, `--font-size-interface`, `--line-height`, `--line-width`, `--radius`, `--caret-width`, `--focus-dim` (opacity of the other paragraphs in Focus Mode) |
| Motion | `--transition-fast` (`120ms`): how long what changes takes to change ([transitions](#transitions)) |
| Headings | `--h1-size` … `--h6-size`, `--heading-weight`, `--heading-color` |

The built-in theme sets them on `:root` and `.theme-dark` only (the lowest specificity), so a
theme overrides any of them with `:root { … }` or `.theme-dark { … }`. Because the derived
colours are mixed from `--accent`, changing the accent changes the selection, the active row
and the links with it.

```css
:root { --accent: #8a4fff; --font-size: 17px; }
.theme-dark { --background: #15161a; }
```

## A scheme, and a theme for each

The colour scheme is light, dark, or the system's (`appearance.setScheme {"scheme": "system"}`: the window tells the session what the system uses, `appearance.setSystemScheme`, and the scheme follows it as it changes). A vault that never chose one is dark (owner's choice, 2026-12-14), and the default theme's accent is warm, a yellow-orange taken from the pyrite stone (`#f0a43c` in the dark scheme, a deeper ochre, `#9c5a0c`, in the light one, dark enough for links on its paper). Each scheme has its own theme, as in Zed (owner's choice, 2026-11-04): Settings › Appearance has a *Light theme* and a *Dark theme*, so switching scheme always shows something made for it, and a theme never has to be written for both.

A theme says which schemes it is made for by its rules (`Stylesheet::variants`): a rule is for one scheme when it is in `@media (prefers-color-scheme: …)` or when every selector asks for the scheme's class (`.theme-dark …`); any other rule (`:root { … }`, `editor h1 { … }`) is for both. So a theme written for Obsidian's two schemes (`.theme-light` and `.theme-dark`, or `:root` and `.theme-dark`) is one theme for both, and a theme of `.theme-dark` rules only is a dark theme.

`appearance.setTheme` puts a theme in each scheme it is made for, or in the one `scheme` asks (refused when the theme has nothing for it). A theme for the other scheme than the one shown shows at once: a fixed scheme switches to it; following the system, it shows when the system does. `appearance.toggleScheme` shows the other scheme from then on (it leaves the system's). The PDF always prints with the light theme.

## Themes shipped with Pyrite

Two dark themes are compiled into the binary, next to the default theme (original work, like it): `appearance.listThemes` lists them with their scheme, `appearance.setTheme {"builtin": "nocturne"}` picks one.

| Theme | Look |
|---|---|
| `nocturne` | a clear night: deep indigo, moonlit headings, amber accent, periwinkle links |
| `ember` | embers in a hearth: warm charcoal, peach headings, coral accent, honey code, airier lines |

Each layers over the default theme like a user's theme, sets only documented variables plus a few rules, and keeps everything under `.theme-dark`: it is a dark theme, and the light scheme keeps its own (a test checks all three). The accent, size and font settings apply over them too. In the vault they are saved by name (`"builtin": true`), never copied into `.pyrite/themes/`. Sources: `crates/style/src/themes/`.

## What CSS is supported

| Area | Supported | Not supported (reported, skipped) |
|---|---|---|
| Selectors | tags, `*`, `.class`, `:root`, `:hover` `:focus` `:active` `:disabled` `:checked`, `:is()` `:where()` `:not()` (of compound selectors), `::selection`, descendant (` `), child (`>`), lists (`,`) | ids, attributes, `+` `~`, other pseudo-classes and pseudo-elements, combinators inside `:is()` |
| Cascade | `!important`, specificity (`:where()` counts 0, `:is()` / `:not()` their most specific argument), source order, inheritance; `inherit` `initial` `unset` on **every** property and shorthand | layers, `@scope`, `revert` |
| At-rules | `@media (prefers-color-scheme: dark \| light)`, `@keyframes` ([animations](#animations)) | everything else (`@import`, `@font-face`…) |
| Colours | `#rgb(a)` `#rrggbb(aa)`, `rgb()` `rgba()` `hsl()` `hsla()` (commas or spaces, `/ alpha`, hue in `deg` `turn` `rad` `grad`), `color-mix(in srgb, a p%, b q%)`, the 148 CSS named colours, `transparent`, `currentColor` | other colour spaces (`oklch()`, `color()`), `color-mix()` in other spaces |
| Lengths | `px` `em` `rem` `pt` `pc` `in` `cm` `mm` `q`, `0`; `calc()` (`+ - * /`, nested), `min()` `max()` `clamp()`; `%` where CSS takes it of the font size (`font-size`, `line-height`) | `vw` `vh` `ex` `ch`, `%` of a container |
| Times | `s`, `ms`, `calc()` of them | a bare number (`0` too, as in CSS) |
| Angles | `deg`, `turn`, `rad`, `grad`, `calc()` of them | a bare number (`0` too) |
| Variables | custom properties (`--x`) and `var(--x, fallback)`, anywhere in a value | `@property` |

### Properties

Each property inherits as in CSS; a shorthand sets all its longhands (those it doesn't
mention go back to their initial value).

| Property | Inherited | Values |
|---|---|---|
| `color` | yes | a colour |
| `background`, `background-color` | no | a colour (`background`: or `none`); images and gradients are refused |
| `font` | yes | `[style ∥ weight]? size[/line-height]? family, …` |
| `font-family` | yes | names, quoted or not; generic `sans-serif`, `serif`, `monospace`; a system family chosen in the settings (`appearance.setFont`, `appearance.systemFonts`) shows by its name, and any other name as the kind of face it says (a theme alone can't load a system family; the PDF keeps its bundled fonts) |
| `font-size` | yes | a length, `%` of the parent, `xx-small`…`xx-large`, `smaller`, `larger` |
| `font-weight` | yes | `normal`, `bold`, `bolder`, `lighter`, 1–1000 |
| `font-style` | yes | `normal`, `italic`, `oblique` |
| `line-height` | yes | `normal`, a number, a length, `%` of the font size; the leading is shared above and below the text, as in CSS |
| `letter-spacing` | yes | `normal`, a length |
| `vertical-align` | no* | `baseline`, `super`, `sub` (`super` raises the run to the line's top); a run in another font (inline `code`) sits on the line's baseline |
| `caret-color` | yes | `auto`, a colour |
| `text-decoration` (`-line`, `-color`) | no* | `none` or `underline ∥ line-through`, a colour, a style (drawn solid) |
| `padding` (`-top` …) | no | 1–4 lengths, not negative |
| `margin` (`-top` …) | no | 1–4 lengths |
| `border` (`-top` …, `-width`, `-style`, `-color`, `-top-width` …) | no | width ∥ style ∥ colour; a side without a style has no border, as in CSS |
| `border-radius` | no | 1–4 lengths `[/ 1–4]` (one radius is drawn: the first) |
| `max-width` | no | `none`, a length |
| `display` | no | `none` hides the node and everything in it; other values are accepted and change nothing |
| `opacity` | no | a number or `%`; it fades the node and everything in it |
| `rotate` | no | `none`, an angle, clockwise: it turns the icon of a button around its middle (and only that) |
| `scale` | no | `none`, a number or `%`, from -10 to 10: it sizes the icon of a button around its middle (and only that); negative, it flips it |
| `transition` (`-property`, `-duration`, `-timing-function`, `-delay`) | no | `none`, or `property ∥ duration ∥ easing ∥ delay`, …: how the node goes to its new look ([transitions](#transitions)) |
| `animation` (`-name`, `-duration`, `-timing-function`, `-delay`, `-iteration-count`, `-direction`, `-fill-mode`) | no | `none`, or `name ∥ duration ∥ easing ∥ delay ∥ count ∥ direction ∥ fill`, …: keyframes the node goes through by itself ([animations](#animations)) |

A declaration whose value doesn't parse is reported with its line and skipped (an earlier
declaration still applies). A value that only fails once `var()` is substituted makes the
property `unset`, as CSS does.

### Transitions

`transition` says how a node goes from one look to the next, when the pointer comes over it or when it is chosen, instead of jumping there.

```css
/* This theme's buttons light up slowly, and go out at once. */
toolbar button:hover { background: var(--accent); transition: background 300ms ease-out; }
toolbar button { transition: none; }

/* The tabs: a time for each colour. */
tabbar tab { transition: color 100ms linear, background 250ms cubic-bezier(0.2, 0, 0, 1) 50ms; }
```

As in CSS, the rule that counts is the one of the look being gone to; a change of mind half-way comes back from where it was, as quickly as it came; what appears appears at once.

| What | Values |
|---|---|
| Property | `all`; `color`, `background` (or `background-color`), `border-color`, `border-radius`, `opacity`, `rotate`, `scale`; `translate` (a switch's knob); `width` (the right panel, sliding in and out and to the chat's width, and the commands over the note: `sidebar.backlinks`) |
| Duration, delay | a time, at most 10 s; a duration isn't negative; a negative delay starts part of the way |
| Easing | `linear`, `ease` (the initial one), `ease-in`, `ease-out`, `ease-in-out`, `cubic-bezier(x1, y1, x2, y2)`, `x1` and `x2` between 0 and 1; `steps(n)` or `steps(n, jump-start \| jump-end \| jump-none \| jump-both \| start \| end)`, `step-start`, `step-end` |

Anything else is reported, and the declaration skipped: another property (a font's size or a box's padding would lay the text out again at each step), a list of more than 16.

**Faster, slower, none.** The built-in theme gives every node `transition: all var(--transition-fast) ease-in-out`, with the weakest of selectors (`*`), so any theme or snippet changes it in one line:

```css
:root { --transition-fast: 250ms }  /* slower */
* { transition: none }              /* none at all */
```

**What opens** is moved by the window's toolkit: menus, windows and tooltips fade in, the left panel slides. They take the time that the root (`app`) gives its `opacity`, whatever the easing; the two lines above reach them too, and `app { transition: opacity 80ms }` sets them apart. There is no `@starting-style`.

**What jumps still:** the note's own text (the caret and what is typed are never late), the Quick Switcher's and the suggestions' lists, the graph and canvases, the toolkit's plain buttons and check boxes in windows. A change of theme shows at once.

### Animations

`@keyframes` names the looks a node goes through, and `animation` makes a node go through them by itself, as in CSS. The built-in theme has none.

```css
/* The chosen tab breathes. */
@keyframes breathe { to { opacity: 0.6 } }
tabbar tab.is-active { animation: breathe 1.5s ease-in-out infinite alternate; }

/* The note open in the explorer goes through three colours. */
@keyframes hues {
  from, to { background: #e06c7540 }
  33%      { background: #98c37940 }
  66%      { background: #61afef40 }
}
sidebar item.is-active { animation: hues 6s linear infinite; }

/* A ribbon button's icon spins by eighths while the pointer is over it, and grows on a press. */
@keyframes spin { to { rotate: 1turn } }
@keyframes pop { 50% { scale: 1.3 } }
toolbar button:hover { animation: spin 800ms steps(8) infinite; }
toolbar button:active { animation: pop 200ms ease-out; }
```

| What | Values |
|---|---|
| Keyframe | `from` (0%), `to` (100%), a percentage, or a list of them; keyframes of one offset are one, the later declaration counting |
| In a keyframe | `color`, `background` (or `background-color`), `border-color`, `border-radius`, `opacity`, `rotate`, `scale`, with `var()`, `em` and `currentColor` read for the node; `animation-timing-function`, the pace from this keyframe to the next |
| Name | a word or a string; `none` is no animation |
| Duration, delay | a time, at most 10 s; a duration isn't negative; a negative delay starts part of the way |
| Easing | as for transitions; it paces each keyframe to the next, not the whole animation |
| Count | a number, at most 1000 (`1.5`: half of the second time), or `infinite` |
| Direction | `normal`, `reverse`, `alternate`, `alternate-reverse` |
| Fill | `none`, `forwards` (it stays as it ended), `backwards` (during the delay, its first keyframe), `both` |

As in CSS: a property no keyframe sets at `from` or `to` takes the node's own value there; of two `@keyframes` of one name, the later counts (a later sheet's, or the one in `@media (prefers-color-scheme: …)` for that scheme); a name no `@keyframes` has animates nothing, without a message; of two animations of one node, the later wins on what both animate. Anything else in a keyframe is reported and skipped (another property is a warning, as `!important` is: valid CSS that changes nothing there), as are a list of more than 16 and more than 32 keyframes.

**The assistant at work.** The built-in theme's only animations: while the chat's model works, where its next words will come, an icon moves and, when nothing is said yet, a word says what it does (`div.chat-waiting > span.chat-waiting-icon, span.chat-waiting-label`), then how long the turn has taken (`span.chat-waiting-time`). `--chat-waiting-icon` picks the icon, given to it as a class, each moving its own way: `wait-star` turns and shrinks (the default), `wait-crystal`, a cube of pyrite, rocks, `wait-ring` spins, `wait-dots` blinks; all go from the accent to pyrite's gold (`--chat-waiting-gold`) and back, the word breathes.

```css
/* Another icon, slower. */
:root { --chat-waiting-icon: wait-crystal; }
span.chat-waiting-icon.wait-crystal { animation-duration: 3s; }
```

**The assistant's steps** step aside from what it says: the line that sums them up (`div.chat-steps`), each step once they are unfolded (`div.chat-step`, `.is-failed` for a call that didn't run as asked), their chevron (`span.chat-fold`), and what a turn cost after its answer (`div.chat-spent`), all in the panel's font. Beside the model's name, how full of the conversation it is (`span.chat-full`, `.is-high` once its beginning is about to be summed up, `:hover`). A note the assistant changed has its line (`div.chat-change`, its *Put back* a `span.chat-put-back`, `:hover`), and a change it asks to make is boxed above the field (`div.chat-question`), the lines it removes and writes in `span.chat-removed` and `span.chat-added`. The built-in theme has them muted, brighter under the pointer (`:hover`), the cost fainter and smaller; what a step holds, once open, is a quote of the note (`blockquote`).

**When it starts.** An animation starts when its node is shown with it: when the window opens, when the pointer comes over a button whose `:hover` has it, when a menu opens. It starts again when the node shows again after it was gone, or names other keyframes; another duration or easing goes on from where it is. A new theme with the same name goes on too. A right-to-left node turns the other way.

**What moves** is what transitions move: buttons, tabs, panels' rows, menus' items, switches. `rotate` and `scale` turn and size the icon of a button (in the ribbon, the bars, the panels, the title bar, a phone's navigation) and the chat's waiting icon: boxes, text and the icons of rows and menus' items don't turn. An animation that never ends keeps the window drawing all the time, as in a browser: a laptop's battery pays for it.

**None at all.** Pyrite has no setting for reduced motion yet. One snippet stops every animation, whatever the theme's selectors:

```css
* { animation: none !important }
```

**Left out:** `animation-play-state` (and `running` or `paused` in the shorthand, which are reported), `animation-composition`, `animation-timeline`, the animation's events, `rotate` about another axis than the screen's and `scale` of two numbers.

### Differences from a browser

- **`vertical-align`** is drawn through a run's descendants, like decorations (`*` in the
  table): inline text has no box of its own.
- **Decorations**: a descendant can turn an underline or a strike-through off
  (`span.marker { text-decoration: none }` inside `del`); in a browser it can't.
- **Layout is Pyrite's**: lines stack, inline runs flow; `display` only hides, `width`,
  `position`, `flex`… are not properties of the subset.
- **Border styles** other than `none` / `hidden` are drawn as solid lines; only the first
  radius of `border-radius` is used.
- **`rotate` and `scale`** turn and size a button's icon, not its box ([animations](#animations)).
- **`::selection`** paints the selection's background; the selected text keeps its colour.
- A line hidden with `display: none` still shows while it holds the caret or the selection:
  what is being edited never disappears.
- Fonts are the bundled families (Liberation Sans, Libertinus Serif, Liberation Mono) and the generic ones; the first family of `font-family` that is one of them, or that says `sans`, `serif` or `mono` in its name, is used; otherwise `sans-serif`.

## Order of the cascade

The built-in theme, then the user's theme of the scheme shown, then snippets in the order they were added, then the **settings** (accent colour, text size, fonts) as `!important` variables on the root. `.theme-dark` on the root and `@media (prefers-color-scheme: dark)` both follow the scheme shown.

## Commands (desktop, CLI, control channel, MCP)

| Command | What it does |
|---|---|
| `appearance.setScheme` / `appearance.toggleScheme` | light, dark or `system`; the other scheme than the one shown |
| `appearance.setSystemScheme` | what the system uses (the window says it; `system` follows it); not saved |
| `appearance.setTheme` | a shipped theme by name (`builtin`), or a theme from `css` or a `.css` file `path`, in each scheme it is made for or the one `scheme` asks; no theme: the default one (for `scheme`, or both) |
| `appearance.listThemes` | the shipped themes (with their scheme) and each scheme's theme |
| `appearance.listSnippets`, `appearance.setSnippet` | the `.css` files of `.pyrite/snippets/` and whether each is on; turn one on or off (its file stays). Settings › CSS snippets draws this list |
| `appearance.reloadSnippets`, `appearance.snippetsFolder` | read the folder and the snippets turned on again, after editing them; create the folder and name it (the window opens it) |
| `appearance.addSnippet` / `appearance.removeSnippet` | a snippet from `css` or a file: written into the folder and turned on; turned off |
| `appearance.setAccentColor` | the accent colour over any theme (`{}`: the theme's own) |
| `appearance.setFontSize` | the note's text size, 8–48 px (`{}`: the theme's own) |
| `appearance.setFont` | the `interface`, `text` or `monospace` font (no `family`: the theme's own) |
| `appearance.checkTheme` | errors (skipped) and warnings (never match) of a stylesheet, with lines, without applying it |
| `appearance.inspect` | the computed style of a path, e.g. `editor > h1 > strong` or `editor p::selection`; `"vars": true` adds the variables in scope |
| `appearance.vocabulary` | the style tree's nodes, the variables, the properties and selectors of the subset |
| `appearance.state` | scheme (as set and as shown), view mode, the theme shown and each scheme's, snippets, settings |
| `workspace.togglePreviewMode` (`Mod+E`), `workspace.toggleSourceMode`, `workspace.setViewMode` | Reading view, Source mode, Live Preview |
| `document.render` | how lines render: element, runs, style nodes, what shows |

```sh
pyrite-cli run --sample --cmd 'appearance.setTheme={"path":"my-theme.css"}' \
  --cmd 'appearance.checkTheme' --cmd 'appearance.inspect={"path":"editor > h1"}'
pyrite-cli run --sample --cmd 'appearance.setAccentColor={"color":"#8a4fff"}' \
  --cmd 'appearance.inspect={"path":"editor a","vars":["--accent","--selection"]}'
```

## Saved in the vault

With a vault open, `appearance.setScheme`, `setTheme`, `addSnippet`, `removeSnippet`,
`setAccentColor`, `setFontSize`, `setFont` and `workspace.setViewMode` save into the vault's
hidden settings folder, and `vault.open` loads it:

```
<vault>/.pyrite/appearance.json      {"scheme": "system", "mode": "livePreview",
                                      "lightTheme": {"name": "violet", "builtin": false},
                                      "darkTheme": {"name": "nocturne", "builtin": true},
                                      "snippets": ["wide"], "accent": "#8a4fff", "fontSize": 18.0,
                                      "fontText": "Liberation Serif", …}
<vault>/.pyrite/themes/violet.css
<vault>/.pyrite/snippets/wide.css
```

A snippet's file is the user's: changing a setting never writes it, so an edit made in another program stays; Reload brings it in. Only `appearance.addSnippet` writes one.

Saving is best effort: a session that may not write there (a confined agent) still changes
the appearance, and the command's result says `"settings": {"saved": false, "reason": …}`.
A hand-edited file is checked like a command's parameters: a bad accent, size or font name is
dropped and reported in `vault.open`'s `appearance.problems`. The one-off toggles (`Mod+E`,
Source mode) are not saved. Names become file names (other characters turn into `-`). A file from before 2026-11-04 names one theme (`"theme"`, `"builtinTheme"`): it goes to each scheme it is made for, and the file is written in the new form at the next change.

## Not yet

`text-decoration: underline` is drawn at the bottom of the line box, so with a tall `line-height` it sits low under the text; the built-in theme colours links instead. The fonts are the bundled ones (`crates/render/src/fonts.rs`): Liberation Sans, Libertinus Serif and Liberation Mono, chosen in Settings › Appearance or by name in `font-family`; a name Pyrite doesn't bundle falls back by its kind (`serif`, `sans-serif`, `monospace`, or a name with one of those words). Fonts installed on the system aren't offered yet. Compatibility with themes written for the reference application's DOM is a non-goal: their selectors target its HTML structure, and Pyrite's variables have their own names (an alias layer may come with the plugin bridge, [extensions.md](extensions.md)).
