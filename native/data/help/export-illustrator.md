**Illustrator** saves an `.ai` file that opens in Adobe Illustrator as a real Illustrator document: your layers and folders arrive as Illustrator layers with their names, every shape is a path you can select, reshape and recolour, gradients are gradients, and your text is live text.

## How to open it

- **Illustrator:** File > Open, and pick the file. Nothing is asked, and the Layers panel shows your layers and folders.
- **Affinity Designer, Inkscape, CorelDRAW, Acrobat:** open it the same way. They read the PDF inside the file, with your layers as PDF layers.

## Several frames

When the animation has more than one frame, the export window asks how to put them into Illustrator:

- **This frame** (the usual choice): the frame you are looking at, as one document.
- **One file per frame:** a zip with a `.ai` file for every frame, each with real layers.
- **One artboard per frame:** one file with every frame side by side as an artboard (Frame 1, Frame 2 and so on). The layers are the same all the way through, and each layer holds the drawing of every frame.
- **Pages:** one PDF page per frame in a single file. This one is a plain PDF: Illustrator asks "PDF Import Options" for the page, and the layers arrive as groups without their names. Use it when the file also goes to programs that read pages.

## What comes across

- **Layers and folders:** names (accents and other scripts too), folders holding their layers (and folders inside folders, as layers inside layers), each layer's opacity and blend mode, and the folder's.
- **Shapes:** fills, lines with their width, joins and caps, see-through colours, and linear and radial gradients with see-through stops. A line painted with a gradient is a real gradient line. A shape with a fill and a line is one path, and shapes with holes are compound paths. A symbol copy is plain shapes.
- **Text** stays live text you can retype, with its font, size, colour, spacing, alignment and opacity. Illustrator needs the font installed: without it (Frameling's Nunito and Inter are not on most computers) it shows another font and keeps the name. For the same letters everywhere, use **Convert to shapes** first. Text animators come as outlines.
- **Pictures:** pixel layers, effects, clipping, masks and bending on bones come in as pictures, with their see-through parts.
- **Hidden layers and folders** arrive as hidden Illustrator layers with their art inside, so you can switch them on there. A visible layer inside a hidden folder stays on its own. A folder with an effect or a mask is one picture, and its hidden layers wait in a hidden folder beside it. Programs that read only the PDF part, and the Pages way, leave them out.

## Good to know

The layer data is written for Illustrator 2026 (version 30) and read back there. If a file ever opens with the PDF Import window, Illustrator is reading only the PDF part, and the layers come in as groups.