**File > Export > Export tileset...** saves your tiles as one picture, with files that tell a game engine where each tile is.

## Godot 4

Leave **Godot TileSet** and **Godot scene** ticked, pick a folder inside your Godot project, and press **Export**. You get:

- **name.png**: the tiles.
- **name.tres**: a TileSet. Animated tiles keep their frames and timing. Collision shapes become a physics layer, custom values become custom data layers, and terrains become a terrain set, so the level is playable straight away (see [Collision shapes](help:tile-collision), [Custom values](help:tile-values) and [Terrains](help:tile-terrains)).
- **name.tscn**: a scene with one **TileMapLayer** for each of your tilemap layers, painted just like yours, flips, turns and all. Each layer is scaled to its pixel size, so the level is the same size in Godot as in Frameling. Drop it into a level.

The files look for the picture right next to them, so any folder in your project works and Godot opens everything without any setting up. Keeping the picture somewhere else? Type where it will live, like **res://art/tiles.png**. The scene turns off smoothing so pixel art stays crisp.

## The picture

- **Columns:** how many tiles across. Auto makes it roughly square. An animated tile's frames always sit side by side on one row.
- **Size:** whole-number scales keep every pixel square.
- **Padding:** empty pixels between tiles.
- **Extrude:** repeats each tile's edge pixels outwards. If you see thin lines between tiles in a game, export with an extrude of 1.

## Other engines

- **JSON** lists every tile's place in the picture, its shapes, values and terrain, and every map as tile numbers.
- **Tiled** files (.tsj and .tmj) open in the Tiled map editor and in engines that read them. Shapes arrive as collision objects and values as properties. Terrains arrive as a property named terrain; Tiled's own terrain sets are not made.

Maps are saved as they are on the frame you're looking at.