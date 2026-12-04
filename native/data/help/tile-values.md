A **custom value** is a name you make up that every tile can carry: *damage*, *solid*, *sound*, *slippery*. You set it per tile, and a game reads it. A spike has damage 2, grass has none.

## Add one

1. Pick a tile in the [Tileset panel](help:tileset) and open **Custom values**.
2. Press **Add a value** (or use **Layers and artboards > Tiles > Add a custom value to tiles...**).
3. Type a name and say what it holds: yes or no, a whole number, a number with decimals, or text. Press **Add**.

Every tile now has that value. Pick a tile and fill it in. A tile you leave alone has the usual empty one: no, 0, or nothing.

## Change it later

Click a value's name to rename it, change what it holds, or remove it from every tile. Changing what it holds converts the values you set where it can, and drops the rest.

## Where it goes

Godot gets the values as **custom data layers** on the TileSet, one per name, so a script can ask a tile what its damage is. Tiled gets them as properties, and the JSON export lists them on each tile.

## Good to know

- Names stay unique. A repeat gets a number added.
- Duplicating a tile copies its values.
- The values live with the tileset in your Frameling file, so an old file with no values opens as it always did.

Related: [Collision shapes](help:tile-collision), [Terrains](help:tile-terrains).