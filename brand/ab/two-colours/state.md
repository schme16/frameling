# fb2-two-colours: state

A is the Before build (development, Stroke and Fill boxes), B is the After build (Colour A and Colour B). Files: `before-*` and `after-*`
(`boxes` is the Colours panel, `shape` is a rectangle dragged out with the defaults, `swapped` is after pressing X and dragging a second one),
each in `-dark` and `-light`.

Decisions (the user's): the two boxes are Colour A and Colour B everywhere (vector and pixel). The brush, pencil, line and paint bucket paint
with A. X swaps A and B (and the corner arrow); Shift+X now brings the other box to the front; Shift+D is still the default pair. A new
shape is filled with A and outlined with B. A right-click in pixel art paints with B. Stored fields stay: `color` + `stroke_on` are box A
(well id "stroke"), `fill_color` is box B (well id "fill"). Command ids are unchanged (`colors.swap` is still the swap command).

Done: logic (fl-doc colour.rs, shapes and bucket in fl-app draw, the gradient and recolour side mapping in colours/gradients.rs), the Colours
panel boxes with A and B letters, the Palette panel boxes, words (commands, choices, help topics, quests, Quill's two lines, tooltips,
hints), tests, goldens refreshed for the new words and keys, help pictures re-shot (colours, colour-picker, fill-and-stroke-boxes, pixel-wells).

Open: the default pair is still a dark A (#1d1b26) and the theme's highlight for B, so a new shape is dark with a gold outline. A one-line
change if B should default to white (`reset_colours` in colour.rs and `initial_ui` in store.rs). Other help pictures that show the whole
window may still show Stroke and Fill; a full `help-media/shoot.py` run on the server refreshes them.
