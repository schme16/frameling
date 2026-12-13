# sheet-gap state (bug-spritesheet-stroke-gap)

Root cause: a pixel stroke only ever writes to the open board's layer grid; PixelEdit/Session drop every pixel outside the grid. The part of
the stroke over another artboard (which the press did not open) was thrown away on commit (not a preview-only problem).

Fix: native/crates/fl-app/src/app/draw/across.rs. While a pixel stroke (pencil, eraser, shade, dither, pixel brush) is held, each other board
the path touches (segment vs box test, so a fast flick over a board counts) gets a part: its own PixelStroke/dab gesture on that board's layer
and drawing, fed the pointer shifted into the board's space, trail replayed on creation. On lift the parts are written in one store.update
inside start_group/end_group together with the open board's commit = one undo step. Live preview: canvas set_extra_live + extra_overlays.

Done: code written (pixel/mod.rs ink_make/ink_part, pixel/edit.rs on_board, dab/mod.rs dab_gesture/dab_part, canvas, host), tests in
across.rs and draw/tests.rs (sheet_run etc).
Next: build + test on media server (flock -s ~/frameling-build/time.lock cargo ...), shoot before/after (brand/ab/sheet-gap), commit.
Vector Brush/Pencil: not changed, shape stays whole on the starting board (vector shapes are not cut to a board).
