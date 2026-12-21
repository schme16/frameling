Draw a line that starts on one artboard and keeps going onto the next, and it carries on. Each board gets its own piece of the line, on its own layer, so a long swoop over a sprite sheet comes out whole instead of losing its middle.

## What carries on

Hold the pen down and drag over the boards. These all do it, on pixel layers:

- **Pencil, Eraser, Shade, Dither, Pixel brush** and **Spray**: the stroke is painted on every board the pointer crosses.
- **Jumble, Blur** and **Sharpen**: they stir, soften or crisp up what is already on each board they cross.
- **Rectangle, Ellipse and Line**: the shape is cut by each board's page, so a wide box shows on every board it covers. With perspective guides showing, every board's piece lies on the same plane.
- **Gradient**: one ramp along the line you drag, so every board it crosses is filled with the part that belongs there.

Each piece lands on the layer with the same name on that board (or the first layer you can draw on), at the frame you are on. One **Undo** takes the whole stroke back, every board together.

If a board has no drawing at that frame yet, the stroke makes one. On a frame that is held from an earlier key, each board does what you told Frameling to do for held frames: a new drawing from this frame on, or change the held one. The first time Frameling asks, every board waits for your answer and then takes it.

## What stays on its own board

- **A selection** belongs to the board you started it on. A box or lasso dragged onto another board stops at the edge of the first, and Frameling says so. Open the other board to select there.
- **Vector layers** keep a shape whole on the board it started on.
- A pixel **selection** only shapes the board you started on, and moving one stays on that board too. Mirror drawing works on every board, around that board's own middle.
- **The clone stamp** copies from the spot you picked, which is on one board, so it paints on that board only.

**Good to know:**
- Boards a stroke never touches are left alone.
- A rectangle you drag back off a board leaves that board as it was.
- A layer that is locked, hidden or not a pixel layer gets no piece.

See also [Artboards](help:artboards) and [Pixel brush](help:pixel-brush).
