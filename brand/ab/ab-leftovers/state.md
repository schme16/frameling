# ab-leftovers (board task 25): state

Done:
- Pixel workspace shapes (rectangle, ellipse) are now filled with colour A and outlined with colour B, the same as Vector
  (`shape_colours` in draw/pixel/mod.rs no longer special-cases the Pixel workspace; lines stay A). Tests in draw/pixel/tests.rs.
  `pixel-rect-before-after-dark.png` / `-light.png`: before (outline only, in A) and after (A inside, B outline), with red/blue and with the defaults.
- Help media re-shot on the media server (both themes): 76 pictures and 35 clips that showed the old whole window / old Tool options panel
  (before | after, dark: `before-after/`). line-style, pixel-shapes and the pixel brush family now show the tool bar with More open
  (new `more_open` helper in help-media/entries.py); palette-panel and palette-lock use the Pixel workspace left dock.
- brand/dialogue/index.html rebuilt with `npm run dialogue:page`.
- Words: pixel-shapes.md (solid in B) and pixel-wells.md (shapes filled A, outlined B).

Kept as they were on purpose: dialogs over a dimmed window, and pictures whose old version shows something the generic entry cannot
reproduce now (aseprite-import, brush-import, crash-notes, curves-levels, ...). Panel crops of other panels (effects, rig, tileset, masks,
repeat, selection-numbers, tile-values, ...) also kept: the right dock now stacks differently and a fresh shot would show the wrong panel.

Next: re-shoot the kept right-dock panel pictures once the right dock settles; pixel-brush-curves clip (old curve editor kept) and
palette-picture (shoot fails on the server, old kept).
