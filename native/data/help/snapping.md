Snapping is a little pull: when a shape you draw or move gets close to something, it jumps onto it so things line up. You choose what it can jump onto.

**Change it**
- Press the **Snap** button at the bottom of the window (**View > Snapping > Snapping options...**, or **Preferences > Snapping**).
- The big switch turns all snapping on or off (**View > Snapping**, **Ctrl+Shift+;**). Hold **Ctrl** while dragging to skip it for one shape.
- Tick or untick any row. Each kind of layer has its own ticks, and your choices are remembered.
- **Snap distance** is how close, in screen pixels, something has to come before it jumps. Drag it up if snapping feels shy, down if it grabs too eagerly.
- **Pen, pencil and brush** have their own tick and **Pull for drawing tools** slider.
- Every row is also a command in the palette (**Ctrl+K**): try "snap to guides".

**What you can snap to**
- **Page edges** and **Page middle**: the border of the page, and its middle across and down.
- **Guides**: the lines you drag out of the rulers ([Rulers and guides](help:rulers-guides)).
- **Grid**: the square or isometric [grid](help:grids-perspective), while it shows.
- **Line ends and points**: the end of another line or a point of another path. [Lines that meet](help:snapping-lines) covers the pen, pencil and brush.
- **Other shapes**: the edges, middles and corner points of the other shapes, so a new shape lines up with what is there. **All layers, not just this one** picks every visible layer (the usual) or only the layer you are on.
- **Equal gaps**: next to other shapes, it settles where the space matches a space already there, and little bars show the sizes. It works while you drag a shape and while you draw one.
- **Perspective lines**: lines and boxes follow the vanishing points, while the perspective guides show.
- **Plugin guides**: the straight lines and boxes a [plugin](help:plugins) draws on your canvas, while it is on and allowed to draw there.
- **Pixel cells** (pixel layers): drawing stays on whole pixels. Untick it to snap pixel layers to guides, the grid and the page too.
- **Angle steps**: with **Shift**, a line turns to the nearest 45 degrees (or toward a vanishing point) and a rotation moves in steps. Shift is something you ask for, so the big switch and Ctrl don't stop it.
- **Other artboards**: moving or sizing an [artboard](help:artboards), its edges and middle line up with the other artboards'.

**What snapped**
A line shows what a shape landed on, in a colour of its own for each kind. A note at the bottom of the canvas says it in words, like "Snapped to guide and page edge".

By default vector layers snap to the page, guides, the grid, line ends and points, perspective lines, plugin guides, other shapes and equal gaps, artboards line up with each other, and pixel layers stick to their cells. Ticks you already changed are kept.