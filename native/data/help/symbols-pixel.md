A pixel sprite can be a symbol, so you can place it again and again, and move, turn, fade and tween it like any other. Put the same coin on a level ten times and animate it once.

**Make one:** pick the pixel layer, go to the frame with the sprite, and press **F8** (**Tools > Symbols > Make a reusable symbol**). The sprite stays exactly where it is and stays pixels.

**Where it goes:** symbols sit on vector layers, so if the pixel layer held only this drawing it becomes that layer, in the same place with the same name and look. If it held other drawings, the symbol gets a new layer just above and the rest stay put. Undo puts it all back.

**Then use it like any symbol:**
- **Ctrl+Shift+T** or **Make in-betweens** on a pixel key does the symbol step for you, then adds the end key to move. See [In-betweens](help:tweens).
- The [one-click motions](help:one-click-motions) (bounce, wobble, pop in) work on pixel art too.
- Drag it out of the **Library** onto a pixel layer and the copy goes on a new layer above.
- **Double-click** it to keep drawing in pixels inside. Every copy changes.

**Turned or resized:** pixel art stays crisp. Its pixels are never smoothed, so a turned sprite keeps hard, square edges.

## Good to know

- Only the painted part goes into the symbol, so it turns and scales around the sprite's own middle.
- F8 takes the drawing at this frame. A layer with several drawings can become one looping symbol instead: see [A symbol that holds a whole animation](help:symbols-frames).
- A **morph** reshapes outlines, and pixels have none, so morphs need vector shapes. In-betweens move pixel art as a whole.

See [Symbols](help:symbols), and [Pixel art](help:pixel-art) to start a sprite.