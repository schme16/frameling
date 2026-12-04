**SVG drawing** exports the frame you're looking at as a picture made of shapes, not dots. It stays sharp at any size, and you can open it in other vector programs to keep working on it.

## What you get

- **Vector layers** become real paths: every brush stroke becomes one filled shape, and shapes keep their curves, fills and outlines.
- **Brush tips** (chalk, charcoal, watercolour, stamps) stay vector, written as plain shapes, so they look the same. Chalk and charcoal that catch on paper ask you how to write them, the first time (see below). See [brush tips](help:brush-tips).
- **Pixel layers** become small rectangles: one for each run of pixels in the same colour. Nothing is lost, every pixel is still there, but a big pixel drawing makes a big file.
- Each layer is its own group named after the layer, so it's easy to find in other programs. Layer opacity is kept. Hidden layers are left out.
- **Folders** are groups too, named after the folder, with the folder's layers inside (and folders inside folders as groups inside groups), even a folder that changes nothing. Other programs read the name from the group's id (spaces and symbols become dashes, and a repeated name gets an underscore). Inkscape shows the folder's own name, spelled the way you wrote it.
- **Blend modes, clipping, masks and colour wash** come across as SVG's own blend modes, masks and filters.
- **Effects** become SVG filters: Soften, Shadow, Colour adjust, Glow and Outline. Pixelate, Film grain, Wave, Colour fringe, Dark corners and Motion blur have no SVG version, so they're left out (the Export window says so first).
- **Inside symbols** the same goes for each symbol's own layers: their blend modes, effects, masks and clipping stay with every copy.
- **Size** only changes how large the picture is when it opens. You can scale it freely later.

## Chalk and charcoal on paper

If your drawing has chalk or charcoal that catches on paper, the Export window asks how to write it:

- **Scale forever** writes tiny shapes. They stay sharp at any size, but the grain is the older, simpler kind, so it looks less like charcoal.
- **Look right** bakes a picture of each line, so it looks just as it does on the canvas. Those lines stop being sharp at any size (each picture is made at twice the file's size), and the file comes out much bigger.
- **Ask me every time** asks again on every SVG export. It's never remembered.

It only asks when such a line is really in the file. Change the answer any time in Preferences, Behaviour.

## Good to know

- SVG is a single still. To get more frames, use [PNG sequence](help:exporting) or one SVG per frame by moving the playhead and exporting again.
- Brush strokes are exported as their finished outline, so they look right but won't be editable as brush strokes in other programs.