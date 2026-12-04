A **VectorCraft** file (.vectorcraft) comes in as vector shapes, not a picture, so you can animate it and export it again.

**Bring one in:** choose **File > Import > VectorCraft file...**, or open it with **File > Open**, or drag it onto the window.

**What comes across:**
- Every path, with its fill, its line (colour, width, round or square ends and joins) and how see-through it is. Curves stay curves.
- Linear and radial gradients, with every colour stop.
- Text, as text you can still edit: words, font, weight, size, spacing, alignment and where it sits. Fonts you don't have are swapped for the nearest one, so install the original to get it back.
- Layers, with their names, order, hiding, locks and see-through. Groups stay together.
- **Artboards.** One artboard sets the size of the drawing. Several come in as several artboards, in the places they had.
- Swatches, as plain colours in your swatches. Greys and CMYK are turned into screen colours.
- An outer glow, as a glow.

**Where it goes.** The first time you bring one in while the drawing already has something on it, Frameling asks whether to add it to this drawing or open it as a new one, then remembers. A file with several artboards always opens as a drawing of its own. Change the answer any time in **Preferences > Behaviour**.

**What can't, and is said:** pictures inside the file, other effects (shadows and the like), pattern fills, dashed lines, gradients that aren't linear or radial, and text in several looks (it takes the first look). Shapes lose their names, since Frameling shapes don't have any.

Good to know:
- A message says **See what was left out** and lists it.
- It is one undo step when you add it to a drawing.
- A file that is damaged, or isn't what its name says, gives a plain message and changes nothing. Nothing in the file is ever run.

For logos from other tools, see [Bringing in an SVG or a logo](help:import-svg).