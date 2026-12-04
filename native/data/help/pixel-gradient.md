Press **F** on a pixel layer, then drag across the picture. The colours run from your **Paint** colour at the start to your **Back** colour where you let go.

On pixel art a gradient is never a smooth blur. It is a few real colours that melt into each other in a pattern of dots, the way pixel artists have always done skies and glows. This is *ordered dithering*.

## The options

- **Colours.** **Palette steps** walks through the palette colours that sit between Paint and Back, so every pixel is a colour you already have. **Two colours** uses only Paint and Back. **Smooth** is a plain blend of the two, for pictures with no palette to keep to.
- **Steps it uses.** With Palette steps or Two colours, a row of swatches shows the colours the gradient will use, first to last. Paint is where it starts and Back is where it ends, and for each stretch between them it takes the palette colour nearest the smooth mix of the two. To steer it, change Paint or Back; to give it more steps, add colours to the [palette](help:palette).
- **Dither.** **Classic** is the usual pattern. **Smooth** is finer and softer. **Chunky** is bold and retro. **Grainy** is scattered like film grain. **Bands** has no dots at all: hard steps.
- **Shape.** **Linear** runs along the line you drag. **Radial** spreads out from where you press, and the end of the drag sets how far it reaches.
- **Covers.** **Everywhere** paints the whole canvas, empty pixels too (good for a sky). **Painted pixels** colours only what is already drawn and leaves empty pixels empty (good for shading a sprite).
- **Where it's see-through.** **Keep** (the usual) leaves what's underneath alone wherever the gradient's own colour is see-through, so dithering with a clear step doesn't rub your drawing out. **Replace** clears it instead.

A small strip at the top of the options shows what you will get.

## Good to know

- **Select first** to keep the gradient to one spot. With nothing selected it goes over the whole canvas.
- Hold **Shift** to keep the direction to 45 degree steps.
- On a layer with the [palette lock](help:palette-lock) on, every colour snaps to the palette.
- One drag is one undo step. Drag again to try another direction; Undo puts it back.
- Find the options in the command palette (**Ctrl+K**): *Gradient: next dither style*, *next colour mode*, and *switch between linear and radial*. Angular and diamond shapes are in the **Shape** choice, or search for them there.

For a hand-painted pattern, use the [Dither](help:tool-dither) brush. On a drawn layer the same tool makes [smooth gradients](help:tool-gradient) in shapes.