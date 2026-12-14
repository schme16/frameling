# sheet-left state (board task 23, subtask of bug-spritesheet-stroke-gap)

Code: native/crates/fl-app/src/app/draw/across.rs (+ pixel/mod.rs, pixel/gradient.rs, pixel/edit.rs, dab/mod.rs, pixel/select.rs, select.rs).
Help: data/help/artboards-across.md (new topic, row in help.json, pictures native/help/artboards-across-{dark,light}.png); goldens blessed.
Script for the pictures: native/scripts/sheet-left-ab.sh (scenes eraser, spray, rect, gradient, select). A = build at 157cdfc0, B = this branch.

Done (each with tests in draw/tests.rs and across.rs):
- Eraser preview on other boards: checked, already right (the old drawing is left off the page for every board the eraser reaches, live). No code change; test added. eraser-preview-*.png show A and B the same.
- Held (non-key) frames: a part now does what the open board's own edit does. Automatic hold + paint: new blank drawing from this frame (earlier frames keep theirs). Other holds: the remembered `draw.heldFrame` answer (new drawing from a copy, or change the held one). Shared drawing: the remembered `draw.sharedDrawing` answer. A part never asks a question. One Undo takes the new keys back.
- Spray, Rectangle/Ellipse/Line, Gradient carry on over each board (spray-*, rect-*, gradient-*.png). Shapes and gradients are reached by the box or line dragged out and re-checked every move; dragging back off a board puts it back. Gradient is one ramp along the drag line.
- Select (pixel box and lasso, vector box and lasso): stays on the board it began on (its grid and its shapes are that board's), cut off at the page, and says so (selection-*.png).
- Frames on boards (shared layers): tests that a stroke across them lands on each board's cel of the shared layer, and makes a missing key.

Left: Jumble, blur/sharpen/clone brushes, perspective shapes on other boards (shape parts ignore guides), moving a selection from one board to another.
Known edge: if the open board asks the held-frame question for the first time, the other boards use the usual answer (new drawing) at once, even if the person then answers the other way.
