# Behaviour parity with Obsidian 1.8.10

> **Last reviewed:** 2026-10-17 · **Last updated:** 2026-10-17 · **Change:** major (first version) · **Target:** Obsidian 1.8.10

What Obsidian 1.8.10 does, observed black-box (the same input given to Obsidian 1.8.10 and to Pyrite,
results read back) and pinned by tests in `crates/engine/src/tests_behavior.rs`. When behaviour
changes, change it here and in the tests together. A row without a test is a wish, not parity.

## Editing

| Input | Obsidian 1.8.10's result | Test |
|---|---|---|
| Enter at the end of a heading | the new paragraph is Normal | `enter_at_the_end_of_a_heading_starts_a_normal_paragraph` |
| Enter inside a heading | both halves stay headings | `enter_inside_a_heading_splits_it_into_two_headings` |
| Backspace at a paragraph start | joins it to the previous paragraph | `backspace_at_the_start_of_a_paragraph_joins_it_to_the_previous_one` |
| Type over a selection, then Undo | the selection comes back, still selected | `typing_over_a_selection_replaces_it_and_undo_brings_it_back_selected` |
| Left with a selection | the caret goes to the selection's start | `left_with_a_selection_collapses_to_its_start` |
| Create note with wikilink, save and reopen | links and markdown formatting round-trip cleanly | `vault_vertical_slice_create_link_save_and_reopen` |
| Bold on a selection (`Mod+B`) | Markdown markers around it: `**word**`, the selection covers the word and its markers | `bold_wraps_the_selection_with_markdown_markers` |
| Bold again on wrapped text | the markers are removed, the selection stays on the word | `bold_again_removes_the_markers_and_keeps_the_selection` |
| Heading with Select All | every paragraph touched by the selection changes kind | `heading_with_select_all_changes_every_paragraph` |

## Known differences

Where Pyrite deliberately differs from Obsidian 1.8.10, and why.

## Revision history

| Date | Change | Summary |
|---|---|---|
| 2026-10-18 | minor | M2.1: inline formatting follows Obsidian (Markdown markers around the selection); heading applies to every touched paragraph |
| 2026-10-17 | major | First version |
