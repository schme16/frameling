# What can be selected, and what right-click does on it

Before this change (d99d9098) and after. "Shape menu" = Cut, Copy, Paste, Duplicate, Delete, Align and space out, Flip, Arrange, Deselect.

| Selectable | Where | Right-click before | Right-click now |
|---|---|---|---|
| Vector shapes / points | canvas | Shape menu, only with a selection tool in hand | Shape menu with any tool in the vector workspace, when the click lands on the picked shapes; selection tools: anywhere |
| Pixel selection | canvas | Shape menu, only with a selection tool in hand | Same. In the pixel workspace only selection tools open it: every other tool keeps painting with colour B (and the "B is none" choice, pixel.rightClickNoBack) |
| Tile cells (tile Select tool) | canvas | nothing (right-click ignored) | Tile menu: Cut, Copy, Paste, Duplicate, Delete, Flip (across, up and down), Send to another layer (move, copy), Deselect |
| Tile in the Tileset panel | panel | Draw, Rename, Duplicate (plain, flipped), Flip, Delete | Same, plus Move earlier / later in the set. Align, cut, copy, paste do not apply to a tile definition |
| Bone | canvas (rig tools), Rig panel list | nothing | Bone menu: Rename, Pin, Add a child bone, Pick parent or child, Remove bone, Remove branch. No clipboard for bones, so no cut/copy/paste |
| Layer / layer pair | Layers panel, Timeline side | Rename, Duplicate, Delete, move up/down, hide, lock, onion, solo, add | unchanged (already its own full menu) |
| Keys and cels | Timeline grid | Copy, Cut, Paste, Delete, move earlier/later, spread, copy to next frame | unchanged (already the same shape) |
| Artboard | Artboards panel | Rename, Duplicate, Delete, move, zoom, export, variations | unchanged |
| Colour swatch | Palette | own menu | unchanged |
| Markers, clips, ruler | Timeline | own menus | unchanged |

Decisions
- Align, distribute and arrange are for shapes and pixels, which sit anywhere on the page. Cells sit on the grid, so lining them up is not meaningful: the tile menu leaves them out. Flip is meaningful: the block mirrors in its own box and each tile is flipped too (flip flags), so the picture really is the mirror image.
- A flip of an odd shape (an L) is refused with a note if its mirror image would land on tiles that were not picked.
- Duplicate on cells copies and pastes: the copy lands a step across and down and is picked.
- Rows are the existing commands (select.flipH, edit.cut, tiles.moveToLayer, rig.deleteBone...), so keys, help and greyed reasons come along. Greyed rows stay and say why.
- No new commands or registry rows: menus.json is unchanged.
