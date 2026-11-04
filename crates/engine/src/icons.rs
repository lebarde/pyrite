//! Command icons as data: original SVG path data on a 24 × 24 grid (drawn for Pyrite, nothing
//! from another product), stroked by whoever shows them. Every command has one
//! ([`CommandSpec::icon`](crate::CommandSpec), filled from [`for_command`] for the built-in
//! ones), so menus, the palette and toolbars show the same picture, and agents can read it from
//! `commands`. Paths use `M L H V C Q A Z` (absolute and relative); circles are two arcs.

/// Every icon by name.
pub const ICONS: &[(&str, &str)] = &[
    // A sheet with a folded corner.
    ("new", "M6 3h8l4 4v14H6z M14 3v4h4"),
    // A hooked arrow; Redo is its mirror image.
    ("undo", "M9 7L5 11l4 4 M5 11h9C17 11 19 13 19 15.5C19 18 17 20 14 20h-3"),
    ("redo", "M15 7l4 4-4 4 M19 11h-9C7 11 5 13 5 15.5C5 18 7 20 10 20h3"),
    // An arrow running round a circle, back to its start.
    ("refresh", "M20 12a8 8 0 1 1 -2.4 -5.7 M20 4v6h-6"),
    // A prompt in a window.
    ("commands", "M3 4h18v16H3z M7 9l3 3-3 3 M12 15h5"),
    // A toothed wheel: a ring, a hub, eight teeth.
    (
        "settings",
        "M6 12a6 6 0 1 0 12 0a6 6 0 1 0 -12 0 M9.5 12a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0 \
         M12 3v3 M12 18v3 M3 12h3 M18 12h3 M5.6 5.6l2.2 2.2 M16.2 16.2l2.2 2.2 M5.6 18.4l2.2-2.2 M16.2 7.8l2.2-2.2",
    ),
    // An open book.
    ("read", "M3 5C6 4 9 4 12 6v14C9 18 6 18 3 19z M21 5C18 4 15 4 12 6v14C15 18 18 18 21 19z"),
    // A pencil.
    ("edit", "M4 20l1-5L15 5l4 4L9 19z M13 7l4 4 M5 15l4 4"),
    (
        "bold",
        "M7 4h6C15.2 4 17 5.6 17 7.75C17 9.9 15.2 11.5 13 11.5H7z M7 11.5h7C16.2 11.5 18 13.3 18 15.75C18 18.2 16.2 20 14 20H7z",
    ),
    ("italic", "M10 4h8 M6 20h8 M15 4L9 20"),
    (
        "strikethrough",
        "M4 12h16 M16.5 7C16 5 14.2 4 12 4C9.2 4 7.5 5.5 7.5 7.5C7.5 9.3 8.8 10.4 11 11 \
         M7.5 17C8 19 10 20 12 20C14.8 20 16.5 18.5 16.5 16.5C16.5 15.4 16 14.6 15 14",
    ),
    // A marker over a line.
    ("highlight", "M9 15l8-8 3 3-8 8z M9 15l-3 3h5l1-1 M4 21h16"),
    ("code", "M9 7l-5 5 5 5 M15 7l5 5-5 5"),
    ("heading", "M6 4v16 M18 4v16 M6 12h12"),
    ("quote", "M5 5v14 M10 8h9 M10 12h9 M10 16h6"),
    ("bullet-list", "M4 5h2v2H4z M4 11h2v2H4z M4 17h2v2H4z M10 6h10 M10 12h10 M10 18h10"),
    (
        "numbered-list",
        "M4 5l1.5-1v5 M3.5 15C3.5 14 4.3 13.5 5 13.5C5.8 13.5 6.5 14 6.5 14.8C6.5 15.8 3.5 17 3.5 18.5h3 \
         M10 6h10 M10 12h10 M10 18h10",
    ),
    ("task-list", "M3 4h5v5H3z M4.3 6.6l1.2 1.2 2-2.6 M3 15h5v5H3z M11 6.5h10 M11 17.5h10"),
    ("code-block", "M3 4h18v16H3z M9 10l-2 2 2 2 M15 10l2 2-2 2 M13 9l-2 6"),
    // Double brackets: `[[ ]]`.
    ("wikilink", "M5 5H3v14h2 M8 5H6v14h2 M16 5h2v14h-2 M19 5h2v14h-2"),
    // Three dots, linked.
    (
        "graph",
        "M9.5 5.5a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0 M3.5 18a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0 \
         M15.5 16a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0 M10.8 7.7L7.2 15.8 M13.3 7.7l3.4 6 M8.5 17.6l7-1.2",
    ),
    // Two sheets.
    ("copy", "M8 8h12v13H8z M16 8V3H4v13h4"),
    // Scissors.
    (
        "cut",
        "M3.5 18a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0 M15.5 18a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0 -5 0 \
         M7.8 16.2L18 3 M16.2 16.2L6 3",
    ),
    // A clipboard.
    ("paste", "M7 4H5v17h14V4h-2 M8 2h8v4H8z M9 11h6 M9 15h6"),
    // Two arrows chasing each other.
    ("repeat", "M17 2l3 3-3 3 M20 5H8a4 4 0 0 0 -4 4v1 M7 22l-3-3 3-3 M4 19h12a4 4 0 0 0 4 -4v-1"),
    ("arrow-left", "M19 12H5 M11 6l-6 6 6 6"),
    ("arrow-right", "M5 12h14 M13 6l6 6-6 6"),
    ("arrow-up", "M12 19V5 M6 11l6-6 6 6"),
    ("arrow-down", "M12 5v14 M6 13l6 6 6-6"),
    ("chevrons-left", "M11 6l-6 6 6 6 M19 6l-6 6 6 6"),
    ("chevrons-right", "M13 6l6 6-6 6 M5 6l6 6-6 6"),
    ("chevrons-up", "M6 11l6-6 6 6 M6 19l6-6 6 6"),
    ("chevrons-down", "M6 5l6 6 6-6 M6 13l6 6 6-6"),
    // Arrows against a wall: to the line's or the note's ends.
    ("line-start", "M4 4v16 M20 12H8 M13 7l-5 5 5 5"),
    ("line-end", "M20 4v16 M4 12h12 M11 7l5 5-5 5"),
    ("doc-start", "M4 4h16 M12 20V8 M7 13l5-5 5 5"),
    ("doc-end", "M4 20h16 M12 4v12 M7 11l5 5 5-5"),
    // A dashed frame around lines.
    (
        "select-all",
        "M4 4h3 M10 4h4 M17 4h3v3 M20 10v4 M20 17v3h-3 M14 20h-4 M7 20H4v-3 M4 14v-4 M4 7V4 M8 9h8 M8 12h8 M8 15h5",
    ),
    // A text cursor (I-beam).
    (
        "cursor-text",
        "M9 4h2a1 1 0 0 1 1 1v14a1 1 0 0 1 -1 1H9 M15 4h-2a1 1 0 0 0 -1 1 M15 20h-2a1 1 0 0 1 -1 -1 M9 12h6",
    ),
    ("sidebar-left", "M3 4h18v16H3z M9 4v16 M5 8h2 M5 11h2"),
    ("sidebar-right", "M3 4h18v16H3z M15 4v16 M17 8h2 M17 11h2"),
    // A tab: a folder-like card.
    ("tab-plus", "M3 19V5h9l2 3h7v11z M12 11v6 M9 14h6"),
    ("plus", "M12 5v14 M5 12h14"),
    ("tab-close", "M3 19V5h9l2 3h7v11z M9.5 11.5l5 5 M14.5 11.5l-5 5"),
    ("tab-next", "M3 19V5h9l2 3h7v11z M8 13.5h8 M13 10.5l3 3-3 3"),
    ("tab-prev", "M3 19V5h9l2 3h7v11z M16 13.5H8 M11 10.5l-3 3 3 3"),
    ("tabs", "M3 20V9h7l2 2h9v9z M6 9V5h6l2 2h7v4"),
    ("x", "M6 6l12 12 M18 6L6 18"),
    // A clock with an arrow going back.
    ("history", "M4 12a8 8 0 1 0 2.3 -5.7 M6.3 6.3V2.5 M6.3 6.3h3.8 M12 8v4l3 2"),
    ("file-text", "M6 3h8l4 4v14H6z M14 3v4h4 M9 12h6 M9 15h6 M9 18h4"),
    ("info", "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M12 11v6 M12 7.5v1"),
    // A question mark in a circle.
    (
        "help",
        "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 \
         M9.5 9.5C9.5 8 10.6 7 12 7C13.4 7 14.5 8 14.5 9.3C14.5 11.5 12 11.5 12 13.5 M12 16.5v1",
    ),
    // The window's buttons: a bar, a square, two squares.
    ("window-minimize", "M6 12h12"),
    ("window-maximize", "M6 6h12v12H6z"),
    ("window-restore", "M6 9h9v9H6z M9 9V6h9v9h-3"),
    ("type", "M5 7V4h14v3 M12 4v16 M9 20h6"),
    // A disc, half hatched.
    ("contrast", "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M12 3v18 M12 7h4.5 M12 11h6 M12 15h5.5"),
    ("eye", "M2 12C5 6 19 6 22 12C19 18 5 18 2 12z M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0"),
    // A painter's palette with three dabs.
    (
        "palette",
        "M12 3C6 3 3 7.5 3 12C3 17 7 21 12 21C13.5 21 14 20 14 19C14 17.5 13 17 13 16C13 15 14 14 15.5 14H18\
         C20 14 21 12.5 21 10.5C21 6 17 3 12 3z M6.5 11a1 1 0 1 0 2 0a1 1 0 1 0 -2 0 \
         M9 7.5a1 1 0 1 0 2 0a1 1 0 1 0 -2 0 M13.5 7.5a1 1 0 1 0 2 0a1 1 0 1 0 -2 0",
    ),
    (
        "braces",
        "M8 4H7C5.5 4 5 5 5 6v3.5C5 11 4 12 3 12C4 12 5 13 5 14.5V18C5 19 5.5 20 7 20h1 \
         M16 4h1C18.5 4 19 5 19 6v3.5C19 11 20 12 21 12C20 12 19 13 19 14.5V18C19 19 18.5 20 17 20h-1",
    ),
    ("droplet", "M12 3C9 7.5 6 10.5 6 14.5C6 18 8.7 21 12 21C15.3 21 18 18 18 14.5C18 10.5 15 7.5 12 3z"),
    ("text-size", "M3 19L8.5 5L14 19 M5 14h7 M15 19l3-8 3 8 M16 16.5h4"),
    // A bar of buttons under lines of text.
    ("formatbar", "M3 14h18v6H3z M6.5 17h2 M11 17h2 M15.5 17h2 M5 5h14 M5 9h10"),
    // A table: a frame, a header row, a column line.
    ("table", "M3 5h18v14H3z M3 10h18 M3 14.5h18 M10 5v14"),
    // A keyboard: three rows of keys, the space bar.
    (
        "keyboard",
        "M3 6h18v12H3z M6 9.5h1 M9.5 9.5h1 M13 9.5h1 M16.5 9.5h1 M6 12.5h1 M9.5 12.5h1 M13 12.5h1 M16.5 12.5h1 M8 15.5h8",
    ),
    ("check-circle", "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M8 12.5l3 3 5-6"),
    ("enter", "M20 4v7a4 4 0 0 1 -4 4H5 M9 11l-4 4 4 4"),
    ("delete-left", "M8 5h13v14H8l-6-7z M11 9l6 6 M17 9l-6 6"),
    ("delete-right", "M16 5H3v14h13l6-7z M7 9l6 6 M13 9l-6 6"),
    // Tally marks: counting words.
    ("tally", "M5 5v14 M9 5v14 M13 5v14 M17 5v14 M3 16L20 8"),
    ("calendar", "M4 5h16v16H4z M4 10h16 M8 3v4 M16 3v4 M8 14h2 M14 14h2 M8 17h2"),
    ("template", "M4 3h16v18H4z M7 6h10v4H7z M7 13h4v5H7z M14 13h3 M14 16h3"),
    ("record", "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0"),
    ("play", "M7 4l13 8-13 8z"),
    ("pause", "M8 5v14 M16 5v14"),
    // Indented lines: a note's headings.
    ("outline", "M4 5h12 M8 10h12 M8 15h10 M12 20h8 M4 5v15"),
    ("folder", "M3 6h6l2 2h10v12H3z"),
    ("folder-open", "M3 19V5h6l2 2h8v3 M3 19l3-9h16l-3 9z"),
    ("folder-plus", "M3 6h6l2 2h10v12H3z M12 11v6 M9 14h6"),
    ("folder-move", "M3 6h6l2 2h10v12H3z M8 14h8 M13 11l3 3-3 3"),
    ("folder-tree", "M3 3h6v5H3z M12 10h9v4h-9z M12 17h9v4h-9z M6 8v11h6 M6 12h6"),
    // A safe: the vault.
    ("vault", "M3 4h18v15H3z M5 19v2 M19 19v2 M8 11.5a3 3 0 1 0 6 0a3 3 0 1 0 -6 0 M11 8.5v-1 M17.5 9v5"),
    ("save", "M4 4h13l3 3v13H4z M8 4v5h7V4 M7 14h10v6H7z"),
    ("trash", "M4 6h16 M9 6V3h6v3 M6 6l1 15h10l1-15 M10 10v7 M14 10v7"),
    // A name field with a text cursor.
    ("rename", "M3 7h13v10H3z M19 4v16 M17 4h4 M17 20h4 M6 12h6"),
    // A crosshair: find it in the file list.
    (
        "locate",
        "M12 2v4 M12 18v4 M2 12h4 M18 12h4 M6 12a6 6 0 1 0 12 0a6 6 0 1 0 -12 0 \
         M10.5 12a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0 -3 0",
    ),
    ("external", "M14 3h7v7 M21 3l-9 9 M18 14v6H4V6h6"),
    ("fold", "M4 6h16 M8 11l4 4 4-4 M4 20h16"),
    ("fold-all", "M7 4l5 5 5-5 M7 20l5-5 5 5 M4 12h16"),
    ("unfold-all", "M7 9l5-5 5 5 M7 15l5 5 5-5 M4 12h16"),
    ("zoom-in", "M3 10.5a7.5 7.5 0 1 0 15 0a7.5 7.5 0 1 0 -15 0 M16 16l5 5 M7 10.5h7 M10.5 7v7"),
    ("zoom-out", "M3 10.5a7.5 7.5 0 1 0 15 0a7.5 7.5 0 1 0 -15 0 M16 16l5 5 M7 10.5h7"),
    ("fit", "M4 9V4h5 M15 4h5v5 M20 15v5h-5 M9 20H4v-5 M9 12a3 3 0 1 0 6 0a3 3 0 1 0 -6 0"),
    ("image", "M3 4h18v16H3z M7 9.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0 -3 0 M3 17l5-5 4 4 3-3 6 6"),
    ("download", "M12 3v12 M7 10l5 5 5-5 M4 17v3h16v-3"),
    ("property", "M4 6h10 M4 11h10 M4 16h6 M18 12v8 M14 16h8"),
    ("minus-circle", "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M8 12h8"),
    ("hash", "M9 3L7 21 M17 3l-2 18 M4 8.5h17 M3 15.5h17"),
    ("search", "M3 10.5a7.5 7.5 0 1 0 15 0a7.5 7.5 0 1 0 -15 0 M16 16l5 5"),
    ("replace", "M4 7h13 M14 4l3 3-3 3 M20 17H7 M10 14l-3 3 3 3"),
    ("file-search", "M12 21H6V3h8l4 4v4 M14 3v4h4 M12 16.5a3 3 0 1 0 6 0a3 3 0 1 0 -6 0 M17.2 18.7L20 21.5"),
    // Two chain links.
    ("link", "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0 -5.7 -5.7l-1 1 M14 10a4 4 0 0 0 -5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1 -1"),
    // A picture between brackets: `![[ ]]`.
    ("embed", "M6 4H4v16h2 M18 4h2v16h-2 M8 15l3-3 2 2 3-4"),
    // An arrow into a sheet: the notes that link here.
    ("backlinks", "M6 3h8l4 4v14H6z M14 3v4h4 M2 14h9 M8 11l3 3-3 3"),
    // A ribbon hanging from a bar, notched at the bottom.
    ("bookmark", "M7 3h10v18l-5-4-5 4z"),
    // A die showing five.
    ("random", "M4 4h16v16H4z M7.5 8h1 M15.5 8h1 M11.5 12h1 M7.5 16h1 M15.5 16h1"),
    ("split", "M3 4h18v16H3z M12 4v16"),
    ("split-h", "M3 4h18v16H3z M3 12h18"),
    // Three cards joined by arrows: a canvas.
    ("canvas", "M3 4h7v5H3z M14 4h7v5h-7z M8 15h8v5H8z M10 6.5h4 M6.5 9v3.5h3 M17.5 9v3.5h-3"),
    ("card-plus", "M3 5h14v10H3z M19 15v6 M16 18h6 M6 9h8 M6 12h5"),
    // An arrow out of a sheet: a new note from the selection.
    ("file-export", "M6 3h8l4 4v4 M18 17v4H6V3 M14 3v4h4 M10 14h11 M18 11l3 3-3 3"),
    ("clock", "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M12 7v5l3 3"),
    // A sweep of dots growing out of one: the vault unfolding in time.
    (
        "timelapse",
        "M3 12a9 9 0 1 0 18 0 M3 12a9 9 0 0 1 9 -9 M12 12l5-5 M11 12a1 1 0 1 0 2 0a1 1 0 1 0 -2 0 \
         M16 3.5v.5 M19 5.5v.5 M20.5 8.5v.5",
    ),
    ("globe", "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M3 12h18 M12 3C9 6 9 18 12 21 M12 3C15 6 15 18 12 21"),
    ("terminal", "M4 17l6-5-6-5 M12 19h8"),
    // A small robot head: agents.
    (
        "agent",
        "M5 8h14v11H5z M12 8V4 M10.5 3.5h3 M9 12.5a1 1 0 1 0 2 0a1 1 0 1 0 -2 0 M13 12.5a1 1 0 1 0 2 0a1 1 0 1 0 -2 0 M9 16h6 M3 12v3 M21 12v3",
    ),
    // Corners pushed out: full screen.
    ("fullscreen", "M3 9V3h6 M15 3h6v6 M21 15v6h-6 M9 21H3v-6"),
    // A target: Focus Mode.
    (
        "focus",
        "M3 12a9 9 0 1 0 18 0a9 9 0 1 0 -18 0 M8 12a4 4 0 1 0 8 0a4 4 0 1 0 -8 0 M11 12a1 1 0 1 0 2 0a1 1 0 1 0 -2 0",
    ),
    // Callouts (#18): one per type, named after its class (`render::callout`), drawn for
    // Pyrite. A pad with its rings: a note.
    ("callout-note", "M6 4h12v16H6z M9 4V2.5 M12 4V2.5 M15 4V2.5 M9 9h6 M9 12h6 M9 15h4"),
    // Bars getting shorter: the gist.
    ("callout-abstract", "M4 6h16 M4 10h12 M4 14h8 M4 18h4"),
    // An `i` in a hexagon.
    ("callout-info", "M12 2.5L20.2 7.25V16.75L12 21.5L3.8 16.75V7.25z M12 11v6 M12 7.5v1"),
    // A box ticked past its edge.
    ("callout-todo", "M4 6h12v14H4z M8 12l3 3 9-10"),
    // A four-pointed star.
    ("callout-tip", "M12 3L14 10L21 12L14 14L12 21L10 14L3 12L10 10z"),
    // A shield with a tick.
    ("callout-success", "M12 3L19 6v5C19 16 16 19.5 12 21C8 19.5 5 16 5 11V6z M9 12l2 2 4-4.5"),
    // A question mark on its own.
    ("callout-question", "M8 8.5C8 6 10 4 12 4C14.5 4 16 5.8 16 7.8C16 10.5 12 11 12 14.5 M12 18.5v1.5"),
    // A `!` in a diamond, like a road sign.
    ("callout-warning", "M12 2.5L21.5 12L12 21.5L2.5 12z M12 7.5v6 M12 16v1.5"),
    // A crossed box.
    ("callout-failure", "M4 4h16v16H4z M8.5 8.5l7 7 M15.5 8.5l-7 7"),
    // A `!` in a burst.
    (
        "callout-danger",
        "M12 2.5L14.6 5.7L18.7 5.3L18.3 9.4L21.5 12L18.3 14.6L18.7 18.7L14.6 18.3L12 21.5L9.4 18.3L5.3 18.7\
         L5.7 14.6L2.5 12L5.7 9.4L5.3 5.3L9.4 5.7z M12 8v4.5 M12 15v1.2",
    ),
    // A beetle: body, head, feelers, six legs.
    (
        "callout-bug",
        "M7.5 14a4.5 6 0 1 0 9 0a4.5 6 0 1 0 -9 0 M10 8a2 2 0 0 1 4 0 M10.5 6.5L8.5 3.5 M13.5 6.5l2-3 M12 8v12 \
         M7.5 11H4 M7.5 15H3.5 M8.5 18.5l-3 2 M16.5 11H20 M16.5 15h4 M15.5 18.5l3 2",
    ),
    // A flask: trying something out.
    ("callout-example", "M9.5 3h5 M10.5 3v6L5 19.5C4.6 20.3 5 21 6 21h12C19 21 19.4 20.3 19 19.5L13.5 9V3 M7.5 15h9"),
    // A speech bubble with two ticks.
    ("callout-quote", "M4 5h16v11H11l-4 4v-4H4z M9 8.5v3 M12.5 8.5v3"),
    // A callout's fold: open (down) or folded (right).
    ("chevron-down", "M6 9l6 6 6-6"),
    ("chevron-right", "M9 6l6 6-6 6"),
    // Back up to a footnote's reference.
    ("footnote-back", "M19 5v6a3 3 0 0 1 -3 3H6 M10 10l-4 4 4 4"),
];

/// An icon's SVG path, by name.
pub fn path(name: &str) -> Option<&'static str> {
    ICONS.iter().find(|(n, _)| *n == name).map(|(_, d)| *d)
}

/// The icon of a built-in command (`""` when it has none: a test keeps that from happening).
pub fn for_command(id: &str) -> &'static str {
    match id {
        "edit.undo" => "undo",
        "edit.redo" => "redo",
        "edit.copy" => "copy",
        "edit.cut" => "cut",
        "edit.paste" => "paste",
        "edit.repeat" => "repeat",
        "caret.left" => "arrow-left",
        "caret.right" => "arrow-right",
        "caret.up" => "arrow-up",
        "caret.down" => "arrow-down",
        "caret.wordLeft" => "chevrons-left",
        "caret.wordRight" => "chevrons-right",
        "caret.paragraphUp" => "chevrons-up",
        "caret.paragraphDown" => "chevrons-down",
        "caret.lineStart" => "line-start",
        "caret.lineEnd" => "line-end",
        "caret.docStart" => "doc-start",
        "caret.docEnd" => "doc-end",
        "select.all" => "select-all",
        "select.set" | "select.text" | "text.insert" => "cursor-text",
        "workspace.commandPalette" => "commands",
        "workspace.toggleLeftSidebar" => "sidebar-left",
        "workspace.toggleRightSidebar" => "sidebar-right",
        "workspace.newTab" => "tab-plus",
        "workspace.closeTab" | "workspace.closeOtherTabs" => "tab-close",
        "workspace.nextTab" => "tab-next",
        "workspace.prevTab" => "tab-prev",
        "workspace.goToTab" | "workspace.tabs" => "tabs",
        "workspace.reopenClosedTab" | "workspace.restoreTabs" | "workspace.setRestoreTabs" => "history",
        "workspace.openSettings" => "settings",
        "workspace.openHelp" => "help",
        "window.minimize" => "window-minimize",
        "window.toggleMaximize" => "window-maximize",
        "window.close" => "x",
        "workspace.toggleFullscreen" | "workspace.setFullscreenMode" => "fullscreen",
        "focus.setDimParagraphs" | "focus.setAllowDelete" | "focus.setTypewriter" => "focus",
        "workspace.togglePreviewMode" => "read",
        "workspace.toggleSourceMode" => "code",
        "workspace.setViewMode" | "document.render" => "eye",
        "document.getText" => "file-text",
        "document.outline" | "workspace.showOutline" => "outline",
        "workspace.showFiles" => "folder-tree",
        "workspace.splitVertical" | "workspace.focusOtherPane" => "split",
        "canvas.new" | "canvas.open" | "canvas.data" => "canvas",
        "canvas.addCard" | "canvas.addGroup" => "card-plus",
        "canvas.addNote" => "file-text",
        "canvas.addMedia" => "image",
        "canvas.addLink" => "globe",
        "canvas.editCard" => "edit",
        "canvas.moveCard" => "arrow-right",
        "canvas.resizeCard" => "fit",
        "canvas.removeCard" => "trash",
        "canvas.connect" => "link",
        "canvas.disconnect" => "x",
        "canvas.undo" => "undo",
        "canvas.redo" => "redo",
        "workspace.splitHorizontal" => "split-h",
        "workspace.unsplit" => "x",
        "workspace.showSearch" => "search",
        "workspace.showTags" => "hash",
        "workspace.showBacklinks" => "backlinks",
        "workspace.showProperties" => "property",
        "document.inspect" | "appearance.inspect" | "appearance.state" | "format.state" => "info",
        "document.setText" => "edit",
        "document.setTitle" | "appearance.setFont" => "type",
        "appearance.setScheme" | "appearance.toggleScheme" | "appearance.setSystemScheme" => "contrast",
        "appearance.setTheme" | "appearance.listThemes" => "palette",
        "appearance.addSnippet" | "appearance.removeSnippet" | "graph.data" => "braces",
        "appearance.setAccentColor" => "droplet",
        "appearance.setFontSize" => "text-size",
        "appearance.toggleFormatBar" | "appearance.setFormatBar" => "formatbar",
        "appearance.toggleHints" | "workspace.hints" => "keyboard",
        "graph.toggleScope" => "graph",
        id if id.starts_with("table.") => "table",
        "app.setLanguage" | "app.language" => "globe",
        "editor.setStrictLineBreaks" => "enter",
        "appearance.toggleInlineTitle" => "heading",
        "appearance.vocabulary" => "read",
        "appearance.checkTheme" => "check-circle",
        "text.enter" => "enter",
        "text.backspace" | "text.deleteWordBackward" => "delete-left",
        "text.delete" | "text.deleteWordForward" => "delete-right",
        "tools.wordCount" => "tally",
        "tools.agentControl" => "agent",
        "recovery.list" => "history",
        "recovery.show" => "eye",
        "recovery.restore" => "undo",
        "recovery.snapshot" | "recovery.setInterval" => "clock",
        "recovery.setKeepDays" => "calendar",
        "tools.openDailyNote" => "calendar",
        "tools.insertTemplate" => "template",
        "tools.recordMacro" => "record",
        "tools.playMacro" => "play",
        "file.new" => "new",
        "file.open" => "folder-open",
        "file.save" | "file.saveAs" => "save",
        "file.rename" => "rename",
        "file.resolveConflict" => "split",
        "vault.refresh" => "refresh",
        "file.delete" => "trash",
        "file.revealInNavigation" => "locate",
        "file.showInSystemExplorer" => "external",
        "file.copyUrl" => "link",
        "file.addAttachment" | "files.setAttachmentFolder" => "image",
        "file.exportPdf" => "download",
        "link.resolveEmbed" => "embed",
        "file.copyPath" => "copy",
        "file.copySystemPath" => "terminal",
        "vault.tree" => "folder-tree",
        "vault.browse" | "vault.folders" | "vault.completeFolder" => "folder",
        "vault.open" => "vault",
        "vault.recent" | "vault.openLast" => "history",
        "vault.forget" => "x",
        "vault.newFolder" => "folder-plus",
        "vault.moveFile" => "folder-move",
        "files.setUpdateLinks" => "link",
        "files.setNewNoteLocation" | "files.setNewNoteFolder" => "folder",
        "files.setNewNoteName" => "new",
        "templates.setFolder" => "template",
        "templates.setDateFormat" => "calendar",
        "templates.setTimeFormat" => "clock",
        "format.bold" => "bold",
        "format.italic" => "italic",
        "format.strikethrough" => "strikethrough",
        "format.highlight" => "highlight",
        "format.code" => "code",
        "format.heading" => "heading",
        "format.blockquote" => "quote",
        "format.codeBlock" => "code-block",
        "format.bulletList" => "bullet-list",
        "format.numberedList" => "numbered-list",
        "format.taskList" | "format.toggleTask" => "task-list",
        "format.toggleFold" | "format.toggleCalloutFold" => "fold",
        "format.foldAll" => "fold-all",
        "format.unfoldAll" => "unfold-all",
        "graph.open" | "graph.openLocal" => "graph",
        "graph.openGlobal" => "globe",
        "graph.close" => "x",
        "graph.zoomIn" => "zoom-in",
        "graph.zoomOut" => "zoom-out",
        "graph.zoomToFit" => "fit",
        "graph.exportSvg" | "document.exportMermaid" => "image",
        "graph.setLocalDepth" => "graph",
        "graph.timelapse" => "timelapse",
        "props.addProperty" => "property",
        "props.editProperty" => "edit",
        "props.removeProperty" => "minus-circle",
        "props.addTag" | "search.tags" => "hash",
        "find.find" | "search.global" => "search",
        "find.replace" => "replace",
        "nav.quickSwitcher" => "file-search",
        "link.insertWikilink" | "link.suggest" | "link.completeWikilink" => "wikilink",
        "link.insertMarkdownLink" => "link",
        "link.insertEmbed" => "embed",
        "link.showBacklinks" | "link.mentions" => "backlinks",
        "link.linkMention" => "wikilink",
        "bookmark.toggleFile"
        | "bookmark.addFolder"
        | "bookmark.addSearch"
        | "bookmark.list"
        | "bookmark.open"
        | "workspace.showBookmarks" => "bookmark",
        "bookmark.remove" => "minus-circle",
        "bookmark.rename" => "edit",
        "bookmark.move" => "refresh",
        "nav.openRandomNote" => "random",
        "workspace.resizeSplit" => "split",
        "link.outgoing" | "workspace.showOutgoing" => "external",
        "link.followLink" => "external",
        "link.openInSplit" => "split",
        "link.extractSelection" => "file-export",
        _ => "",
    }
}
