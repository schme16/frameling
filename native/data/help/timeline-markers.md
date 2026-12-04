A **marker** is a little flag on one frame with a name. It doesn't change what you see. It tells a game *when* something should happen: play the footstep sound, flash the screen, spawn a puff of dust.

## Adding one

- **Double-click** in the markers row (the thin row under the numbers) at the frame you want.
- Or use **Add a marker here** from the command palette, to drop one on the current frame.

Type a name, like *footstep*, and press Enter.

## Changing one

- **Double-click** a marker to rename it.
- **Drag** it to move it to another frame.
- **Right-click** it to delete it.

Markers come out in exports as events.

Good to know: markers and clips belong to the main scene, so inside an open [symbol](help:symbols) their rows give way to a note and nothing can be added there. A marker made from inside would land on the scene at the symbol's own frame number and fire at the wrong moment. Go back out of the symbol to use them. To name frames inside a symbol (a mouth shape, say), see [lip sync](help:lip-sync).