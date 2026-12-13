A **tilemap layer** is a grid you paint with tiles from the [Tileset panel](help:tileset). Change a tile and every copy of it in the map changes too.

Add one with the **Tiles** button beside **Vector** and **Pixel** at the top of the Layers panel or the timeline's layer list, from a layer's right-click menu (**Add a tile layer above**), or with **Layers and artboards > Layer > New tile layer**. It sits with your other layers, so you can draw a character on a pixel layer in front of it.

## The tile tools

On a tilemap layer the tool strip shows the tile tools. They use the same keys as the drawing tools:

| Tool | Key | What it does |
| --- | --- | --- |
| **Tile brush** | B | Click or drag to place the tile. **Shift+click** draws a straight line. **Alt+click** picks up a tile from the map. |
| **Tile rectangle** | R | Drag to fill a rectangle. **Alt+drag** clears one. |
| **Tile fill** | G | Fills a joined-up area of the same tile (or of empty slots). |
| **Tile eraser** | E | Drag to clear tiles. |
| **Pick tile** | I | Click a tile on the map to paint with it, turned the same way. |

A see-through copy of the tile follows the pointer, so you can see where it will land.

## Flipping and turning

Paint a tile mirrored or turned without drawing a new one:

- **Shift+H** flips it left to right.
- **Shift+V** flips it up and down.
- **Shift+R** turns it a quarter clockwise (square tiles only).

The buttons are in the Tool options panel too. Game engines get the same flips, so nothing needs redrawing there.

## Where the grid starts

If your tiles do not start at the stage's top-left corner, see [Where the tile grid starts](help:tile-grid).

## Size

A tilemap layer is as big as the stage, in whole tiles. Its **pixel size** matches your pixel layers, so tiles and sprites line up. Tilemaps animate like any layer: add a key to change the map on a later frame.

To use the level in a game, see [Exporting a tileset](help:export-tileset).