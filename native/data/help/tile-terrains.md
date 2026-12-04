A **terrain** is a kind of ground: grass, water, a brick wall. Tiles of one terrain fit together by their edges, and when you paint, Frameling picks the edge or corner tile that fits what is next to it. Draw a blob of grass and its rim sorts itself out.

## Set one up

1. Open **Terrain** under the tiles in the [Tileset panel](help:tileset) and press **Add a terrain**. Give it a name and a colour.
2. Pick a tile and choose the terrain in **This tile is**.
3. Click the squares around the tile that touch the terrain. A filled square means that side or corner joins up. Corners are the round ones.

**The quick way:** press the little tiles button on the terrain's row. Frameling draws a whole set of edge tiles in its colour, already marked up, ready to paint with. Draw over them to make them yours.

**Another quick way:** for tiles you drew on a see-through background, press **Guess from the picture** and it marks the edges from where the tile is painted.

## Paint with it

Pick any tile of the terrain and use the **Tile brush**, **rectangle** or **fill**. The tile you place, and the ones around it, swap to the edge or corner that fits. The **eraser** heals the edges too. A tile that already fits is left alone, so a flower tile you put down on purpose stays.

The first time, Frameling tells you it is picking edges and lets you change that. Turn it on or off any time with **Alt+Shift+E**, the **Auto edges** button in Tool options, or Preferences > Behaviour.

## What to match on

**Corners and sides** is the full set of 47 tiles. **Sides only** and **Corners only** need 16. Pick it under **Match on**.

## Good to know

- A terrain tile with no tile that fits exactly uses the closest one.
- Godot gets a **terrain set** with your terrains and every tile's edges, so its own terrain painting works too.
- Deleting a terrain takes its tiles out of it. The tiles stay.

Related: [Collision shapes](help:tile-collision), [Custom values](help:tile-values).