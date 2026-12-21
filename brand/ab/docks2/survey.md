# Panels in side docks and bottom docks: survey

Every panel in `native/data/registry/panels.json` (31), each docked on the right (rail style, 230 and 460 px wide, window 1400x900) and along the
bottom (200 and 300 px tall), dark theme, on the media server. Run it again with `native/scripts/dock-survey.sh` (`SELECT=1` picks every shape first,
`PROPS=1` adds the Properties list, `DOCS=` gives Tileset, Rig and Artboards something to show). Pictures: `before-sheets/` puts the four views of one panel (side 230, side 460, bottom 200, bottom 300) on one page, from the build before
this work. The before and after of the panels that changed are in the `look-*` pictures.

## The shared rule

First pass (d99d9098): `dock/ui.rs` `body_rect` gives a one-column panel a 460 px column in a wide, short dock; `FILLS_WIDTH` lists the panels that
lay themselves out across the whole width; Colours puts its two halves side by side when each can be 280 px.

Now it lives in `dock/flow.rs` and the panels reuse it:

- `is_wide(rect)`: wider than 690 px and more than twice as wide as tall (a bottom or top dock).
- `cols_for(width, min, max, gap, max_cols)`: how many columns of at least `min` fit, and how wide each is. Colours, Palette (ramps) use it.
- `split_widths` and `Two`: a panel in a main part and a side part, side by side when both fit, stacked when they do not. Preview, Palette,
  Effects, Artboards use it (and Layers does the same by hand, with its list and its settings).
- `assign(heights, n)`: for a longer run of sections, which column each goes in (in order, tallest column as short as it can be). Tested; no panel
  needs more than two parts yet, so `columns` has no caller beyond the tests.
- Controls that clip in a narrow dock now use `horizontal_wrapped`.

## What each panel did before

Key: ok = flows, nothing to fix; wrap = a row of controls ran past the edge of a narrow dock; waste = a wide dock showed one 460 px column and a
lot of empty room, or had to scroll for what would fit beside it.

| Panel | Side 230 / 460 | Bottom 200 / 300 | Fix |
|---|---|---|---|
| tool-options | ok (Properties section) | waste: 460 column, scrolls | none: the tool bar along the top carries the same options |
| timeline | ok | ok (it is the bottom panel) | none |
| colors | ok | fixed in the first pass | none |
| palette | ok but 1 ramp a row, buttons under | waste: 4 chips a row, 460 column | ramps flow across, buttons beside |
| tileset | ok | ok, uses the width; terrain section under the tiles | none (the 9 rows inside are wide-aware) |
| selection-numbers (Position) | ok | ok, scrolls at 200 | none |
| align | wrap: the Gap box and the 6th button clipped | ok | wrap |
| symbol-props (Motion) | ok | ok | none |
| effects | ok | waste: 460 column, scrolls | layer settings left, effects right |
| draw-on | ok | ok | none |
| clip-play | ok | ok | none |
| particles | ok | waste: 460 column | fills the width, buttons in one row |
| convert | ok | ok | none |
| clip-drawings | ok | ok | none |
| camera | ok | ok | none |
| text | ok | ok | none |
| repeat | wrap: two buttons in a row ran past the edge | ok | wrap |
| clip-flow | graph shrinks in a narrow dock, still readable | ok | none |
| rig | ok | ok | none (needs a rigged drawing to show more; `DOCS=` has one) |
| layers | ok | waste, and the Blend box clipped at 200 | list left, settings right |
| artboards | wrap: Variation clipped | waste: the settings clipped under the list | list left, settings right; buttons wrap |
| notes | ok | ok | none |
| lipsync | ok | ok | none |
| preview | wrap: Pause/Looping/Quill, Size and What it plays ran past the edge | waste, and clipped at 200 | picture left, controls right in two columns; buttons wrap |
| slices | ok | ok | none |
| quests | ok | ok | none |
| quill-pet | ok | the room picture is cut off when short (still so) | not done: the Room tab is 700 lines of its own |
| history | ok | ok | none |
| help | ok | ok | none |
| scripts | ok | ok (bottom panel) | none |
| library | ok | ok | none |

Not seen: panels that show nothing until something is picked or a layer of the right kind is active were shot twice, with and without `SELECT=1`;
Slices needs a pixel layer and Rig a rigged drawing, so their busy states were read from the code (rows are `horizontal_wrapped` or one column).

## Not done

- Properties (the default right-hand list) keeps its one column of folding sections: dragging a section by its header and scrolling to a revealed
  section both depend on the sections being one above the other. Dragged wide, each section lays itself out for the width it gets (Colours, Palette).
- Tool options, Tileset, Quill, Position and Size: left as they are, see the table.
