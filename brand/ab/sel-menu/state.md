# sel-menu state

Done: the right-click menu on a selection now covers tile cells (tile Select tool) and bones, and opens with any tool in the vector
workspace when the click lands on the picked shapes (see survey.md). Tile menu: Cut, Copy, Paste, Duplicate, Delete, Flip (mirrors the
block and each tile), Send to another layer, Deselect. Bone menu: Rename, Pin, Add child, Pick parent/child, Remove, Remove branch.
Tileset panel tile menu gained Move earlier/later.
Pure logic: fl_doc::tiles::pick::flip_picked. Menu layouts and tests: fl-app draw/sel_menu.rs.
Shots: run-scene.sh <scene> on the media server (tiles, shapes, bone steps files); PNGs here are cropped 800x540, both themes.
Not done: nothing known. Pixel workspace + non-selection tool still paints with colour B on right-click (kept on purpose).
