**Moving SVG** saves the whole animation as one SVG file that plays by itself. Put it on a web page like any picture (an `<img>` tag works), and it stays sharp at any size.

## How it works

Every different drawing is written once and shown only on its frames. Symbol copies that glide, grow or turn are written once and moved frame by frame. The camera moves each layer the same way.

It uses **CSS animations** inside the SVG rather than SVG's own animation tags (SMIL). Both play in Chrome, Edge, Firefox and Safari, also inside an image tag, but CSS can move a symbol copy with one transform (SMIL can't turn, slant and resize together in the right order), web pages can pause it or jump to a frame with the standard animation controls, and SMIL has been close to being dropped by Chrome before.

## Options

- **Loop forever:** play round and round, or once and stop on the last frame. A clip sets it for you: a clip that plays 3 times makes a file that stops after the 3rd.
- **Transparent background** leaves the stage colour out.

## Good to know

- **Morphs (shape tweens)** are a drawing per frame, so long morphs make bigger files.
- **Blend modes, masks, clipping, colour wash and effects** carry over as in the still [SVG](help:export-svg). Effects that change over time switch once per frame. Pixelate, Film grain, Wave, Colour fringe, Dark corners and Motion blur are left out.
- Chalk and charcoal that catch on paper work as in the still [SVG](help:export-svg): tiny shapes that scale forever, or a picture of each line that looks right but makes a much bigger file. A drawing that is held for several frames is baked once.
- Particles that draw a symbol write the symbol once and place it for every particle.
- Pixel layers become rectangles, like the still SVG, so a lot of pixel art makes a big file. A [video or animated PNG](help:export-video-gif-apng) suits that better.