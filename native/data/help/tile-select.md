Need to shift part of a level, or send a patch of tiles to another layer? The **Select** tool on a [tilemap layer](help:tilemaps) picks cells and carries the tiles in them. Press **V** to use it.

## Picking cells

- **Drag a box** over the cells you want. They get an outline.
- **Shift+drag** adds another box, so you can pick patches that aren't touching.
- **Ctrl+drag** takes cells away. So does **Alt+drag** from a cell that isn't picked.
- **Ctrl+A** picks the whole map. **Esc** lets go.

Empty cells can be picked too, so a block keeps its shape when copied.

## Moving them

- **Drag** the picked cells to carry the tiles by whole cells. They stop at the edge of the map, so nothing is lost.
- **Alt+drag** from a picked cell carries a **copy**.
- The arrow keys nudge them one cell, and Shift with an arrow nudges them 10, like the pixel Select tool.
- **Delete** empties the cells.

## Cut, copy and paste

**Ctrl+X**, **Ctrl+C** and **Ctrl+V** work on tiles, flips and turns included. A paste lands in the cells it was copied from and picks them, so you can drag it where you want. On another tile layer it lands there. Paste again on the same layer and each paste steps a cell down and across.

## To another layer

With cells picked, use **Move tiles to layer...** or **Copy tiles to layer...** (in the Tool options, the **Layers** menu or **Ctrl+K**), then pick the layer. The tiles land in the same cells.

## When tiles are in the way

If moved, pasted or sent tiles would land on other tiles, there are three answers:

- **Replace them** puts yours down over the ones there. Undo puts them back.
- **Keep what's there** only fills empty cells. A tile that would land on another stays put.
- **Ask me each time** is how it starts. The question also has **Cancel**, which changes nothing.

Tick **Remember my choice** on the question to stop being asked. It holds for every drawing, and you can change it in Preferences, Behaviour, **Tiles in the way**.

One drawing can answer differently. In the Select tool's options, **When tiles are in the way** can be **Use my preference** (the default) or its own answer, kept in the file. The **Tiles** menu and Ctrl+K have these too. Old drawings use your preference. When it answers for you, a short note says what happened.

If tiles would fall off the edge of the other layer's map, nothing moves, and you're told why.

## Good to know

- Every move, paste and send is **one Undo step**, even across two layers.
- The pick isn't saved in your file. Change layer or tool and it lets go.
- Tile layers in a drawing share one [tileset](help:tileset), so tiles look the same wherever they land.
