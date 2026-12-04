Most levels have a tile edge right at the top-left corner of the stage, and that is how Frameling starts. A drawing brought in from Aseprite can start its tiles a few pixels in. Tell Frameling where, and the tiles line up.

## Type it

1. Open the [Tileset panel](help:tileset) and press the **tile size** button (it says 16 × 16 to begin with).
2. Fill in **Grid starts at x, y**. They are pixel counts from the stage's top-left corner. **0, 0** means the tiles start at the corner.
3. Press **Set**.

## Or drag it

With a tile tool on a tilemap layer, hold **Alt** (or keep the tile size form open) and a **round handle** appears on the first tile corner. Drag it. It stays out of the way the rest of the time, so a click at the stage corner paints as usual. Blue lines show where the tiles will fall, and a message says where the grid starts when you let go.

## Good to know

- The grid can start anywhere inside the first tile. Pick a bigger number than the tile is wide and it stops at the last pixel.
- Tiles already on the map move with the grid. Nothing is lost.
- It is one step on the undo list.
- The Godot and Tiled exports use the same start, so the level lines up in the game too.

Related: [Tiles and the Tileset panel](help:tileset), [Tilemap layers](help:tilemaps).