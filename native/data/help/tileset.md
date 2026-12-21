A **tile** is a small square picture, like a patch of grass or a brick. A **tileset** is all of them together. You draw each tile once, then paint whole levels with them on a [tilemap layer](help:tilemaps).

## Make a tile

1. Open the **Tileset** panel (View > Tileset).
2. Press **+** (New tile), or **Make my first tile** when there are none yet.
3. **Double-click** the tile. It opens on the canvas, big, with [tile mode](help:tile-mode) on so you can see it repeat.
4. Draw it with the brush, eraser and paint bucket, like any pixel art.
5. Press **Done** at the top of the canvas (or **Ctrl+Enter**). Every place the tile is used updates.

Undo works while you draw the tile, and the whole visit counts as one step afterwards.

## The panel

- **Click** a tile to paint with it.
- **Double-click** it (or press **Enter**) to draw it.
- **Drag** tiles to put them in a different order. Maps don't change.
- **Double-click the name** (or press **F2**) to rename it.
- **Ctrl+click** (**Cmd** on a Mac) adds a tile to your choice, or takes it away again. **Shift+click** chooses everything from the last tile you clicked to this one. A plain click goes back to one tile, and so does **Esc**, or a click on bare space. You still paint with the one you clicked last.
- With several chosen, the buttons for **Duplicate** and **Delete** do all of them, and **right-click** one of them for a menu of what makes sense for many: **Duplicate**, **Duplicate flipped**, **Flip** and **Delete**. Each is one Undo step. **Choose all tiles** in the palette (Ctrl+K) picks the lot.
- **Right-click** it for more: **Duplicate**, **Duplicate flipped across** or **up and down** (a mirrored copy, the original stays as it is), and **Move earlier** or **later in the set**, and **Flip across** or **Flip up and down**, which flip the tile itself, so every place it's used on a map flips too. Its blocking shapes and terrain edges flip with it.
- The buttons along the top: new, duplicate, draw, delete, [tile mode](help:tile-mode), and the **tile size** (16 × 16 to begin with). Changing the size crops or pads every tile from its top-left corner. The same form has **Grid starts at x, y**, see [Where the tile grid starts](help:tile-grid).

Deleting a tile empties the places it was used. Undo puts it all back.

Under the tiles, the picked tile has **Collision** (what it blocks), **Custom values** and **Terrain** (edges that pick themselves). See [Collision shapes](help:tile-collision), [Custom values](help:tile-values) and [Terrains](help:tile-terrains).

## Animated tiles

Water, torches and conveyor belts can move. Open the tile and use the timeline as usual: add a key (**N**) for each new frame, and stretch a key to hold it longer. The tile plays everywhere it is used, and exports keep the frames and their timing. A number on the tile in the panel says how many frames it has.