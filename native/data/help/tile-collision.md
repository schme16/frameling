A tile can be more than a picture: give it a **collision shape** and a game treats it as something solid. A wall blocks, a floor holds you up, a spike hurts. The shape goes into Godot's TileSet, so a level is playable the moment you open it.

## Make a tile solid

1. Pick a tile in the [Tileset panel](help:tileset).
2. Open **Collision** under the tiles and press **Whole tile** (a box over all of it), or **Box** or **Shape** to draw your own.
3. **Box:** the tile opens big on the canvas. Drag to draw a box, snapped to pixels. Half a tile makes a ledge, a thin strip makes a spike.
4. **Shape:** click to place corners, then click the first corner again (or press **Enter**) to close it. **Backspace** takes back a corner. Good for slopes.
5. Press **Done** (or **Ctrl+Enter**) when you've finished the picture too. One tile can have several shapes.

## Changing a shape

- **Drag a corner** to move it. A box keeps its opposite corner still.
- **Click a shape** to pick it, then drag inside it to move it, or press **Delete** to remove it.
- **Clear** takes all the shapes away. Undo works the whole time.

## One-way platforms

Tick **One-way platform** and things land on the tile from above but jump up through it from below. It needs a shape first.

## See what is solid

**View > More view tools > Show collision shapes over the level** (**Alt+Shift+C**) draws every tile's shape over your tile map in pink. A dashed line means one-way. Turned or flipped tiles show their shape turned or flipped too.

## Good to know

- A tile with a shape wears a small pink square in the panel.
- Duplicating a tile copies its shape. Changing the tile size pulls shapes inside the new size, and a whole-tile box stays whole.
- A game engine needs the files from [Exporting a tileset](help:export-tileset). In Godot the shapes arrive on a physics layer of the TileSet.

Related: [Custom values](help:tile-values), [Terrains](help:tile-terrains).