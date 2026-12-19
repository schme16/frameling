# sheet-gap state (bug-spritesheet-stroke-gap): DONE

Root cause: a pixel stroke only writes to the open board's layer grid; PixelEdit/Session drop every pixel outside it, so the part over
another artboard (which the press did not open) was thrown away when the pen lifted (not a preview-only problem).

Fix: native/crates/fl-app/src/app/draw/across.rs. While a pixel stroke (pencil, eraser, shade, dither, pixel brush) is held, each other board
the path touches (segment vs box, so a fast flick over a board counts) gets a part: its own stroke on that board's layer and drawing, fed
the pointer shifted into that board's space. On lift all parts are written in one store.update inside start_group/end_group with the open
board's commit: one undo step. A board with nothing at the frame gets a key made by the stroke. Live preview: canvas set_extra_live.
Vector Brush/Pencil: unchanged, the shape stays whole on the starting board.
Pictures: brand/ab/sheet-gap/sheet-gap-{dark,light}.png (script native/scripts/sheet-gap-ab.sh, sheet-gap-doc.py).
