Drawings often have empty see-through space around the art. **Trim to what's visible** cuts that space off, so each picture is only as big as what you drew.

Find it in the [Export](help:exporting) window, under **Empty edges**. It starts off. Frameling remembers it for the drawing, like the other export choices.

## What gets cut

- **A picture** (PNG, JPEG or WebP) is cut to the smallest box around what you drew.
- **Layers or artboards, a file each:** every file is cut to its own art, so a small sword and a big shield come out at their own sizes. See [Exporting layers, artboards and the name](help:export-items).
- **A PNG sequence** cuts each picture to its own art.
- **A sprite sheet** cuts each sprite. The files for Godot, Unity, Phaser, PixiJS and the other engines say how much was cut off each one, so every sprite still lines up where you drew it. See [Sprite sheets](help:export-sprite-sheets).
- **GIF, animated PNG, animated WebP and videos** get one box that fits every frame, so nothing jumps or wobbles when it plays. A video is rounded out to an even size, which videos need.

## What counts as visible

Anything that isn't completely see-through, on layers that are showing. A hidden layer doesn't hold the edges open, and neither does a page colour: if your page is painted, Frameling still cuts to the art and keeps the page colour inside the picture.

## Good to know

- A frame with nothing visible comes out as one see-through pixel, and Frameling says so when it's done. It never stops the export.
- A trimmed picture on its own doesn't remember where it sat on the page. If that matters, use a sprite sheet, whose files do.
- A CSS sprite sheet that plays as one animation keeps every frame whole, so it isn't trimmed.
- SVG, Lottie, PDF, Illustrator and Photoshop files, app icons, favicons, stickers and contact sheets aren't pictures with edges to cut, so the option isn't there.
- On the command line, `--trim` turns it on for any of these formats.
