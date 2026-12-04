Each way of picking is its own tool in the toolbar, so you can see them all and reach any of them in one press:

- **Box** (**V**): drag a rectangle (a *marquee*).
- **Lasso** (**Shift+L**): draw round what you want. Hold **Alt** as you let go and each **Alt+click** adds a straight side; click without Alt, click the first point, or press **Enter**, to finish.
- **Polygon** (**Shift+G**): click each corner, one at a time, then close it: click the first corner again, or press **Enter** wherever you are. **Escape** gives up on it. Good for anything with straight edges, where a freehand lasso wobbles.
- **Magnetic lasso** (**Shift+E**): trace roughly round something and the outline clings to its edge. Click to place a point yourself, **Backspace** takes the last one back, **Enter** closes it. See [Magnetic lasso](help:select-magnetic).
- **Magic wand** (**W**): click a colour to pick it. **Colour match** lets close colours in too, and turn off **Only touching pixels** to pick that colour everywhere. Shortcut: **W**.

The selected part gets a crawling dashed edge (*marching ants*).

They all share one selection, so you can start a box, then switch to the lasso and add to it.

**Adding and taking away.** Hold **Shift** to add to the selection, **Alt** to take away (start outside the selection), both to keep only the overlap. Or set **Selection mode** in the options to **New**, **Add** or **Remove**.

**Moving.** Drag inside the selection to move those pixels (Shift keeps it straight). The arrow keys nudge one pixel, ten with Shift. The pixels float above the drawing while you move them, and land when you deselect, pick another tool, or change frame or layer. However many drags and nudges it took, it's **one undo step**. Undo while they're still floating just puts them back. Undo and Redo bring the selection back too, as it was before and after each step.

**Copying.** Hold **Alt** and drag inside the selection to drag a copy, leaving the original. **Ctrl+D** (*duplicate*) makes a copy one pixel down and right, ready to drag. If you'd rather Alt always took away, change it in Preferences, Behaviour.

**Copy, cut and paste.** Ctrl+C, Ctrl+X and Ctrl+V work on the selected pixels. A paste lands in the same place, floating, ready to drag. It works across frames and layers.

**Everything else stays inside.** With a selection:

- Painting (pencil, brush, eraser, shade, dither, shapes, the paint bucket) only changes selected pixels.
- **Delete** clears the selected pixels.
- The flips and turns in **Tools > Arrange, group and transform** work on just the selection, around its middle, and the selection turns too.
- **Add outline** goes round just the selected art, onto empty pixels.
- **Reduce to palette** changes only the selected pixels.

**Ctrl+A** selects everything, **Ctrl+Shift+I** inverts (selects everything else), **Escape** lets go. The selection stays put when you change frame, so you can work on the same spot frame after frame.