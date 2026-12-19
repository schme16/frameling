The paint bucket works on pixel art the way it does on vectors: keep your lines on one layer, your flat colour on the one below, and fill inside the lines. Without help a pixel layer only sees itself, so a colour layer under your line art would flood the whole page.

With colour A set to none, the bucket pours clear: the patch you click goes back to see-through.

**Fill under your lines:**
1. Put your line art on one pixel layer and add an empty pixel layer under it.
2. Pick the lower layer, then the **Paint bucket** (**G**).
3. Tick **Use lines from all layers** (or search the palette for **Paint bucket sees lines on all layers**).
4. Click inside a shape. The colour stops at your lines.

The lines can be pixels or vector shapes on any visible layer. A layer that covers most of the picture, like a background, is treated as a backdrop and ignored, so it can't wall everything in. Click right on a line and Frameling says so instead of filling.

**Colours that are close but not the same:** raise **Colour match**. The bucket then fills every joined-up pixel within that many per cent of the colour you clicked, which tidies noisy or smoothed art in one go. Pixels more different than that stay, so a lighter edge survives. **Exact colour** (the default) fills only the very same colour.

Both work with **Only touching** off (every pixel of the colour, joined up or not; **Only touching** in the tool bar), mirror drawing, tile mode, a selection (the colour stays inside it) and a locked palette.

**Swapping a colour in other frames and layers:** with **Only touching** off (**Fill all of this colour** on), hold **Shift** as you click to reach every frame of the layer, **Ctrl** (Cmd on a Mac) to reach every pixel layer on this frame, or both for every layer and every frame. The colour you click is swapped for your colour A in one undo step. It ignores a selection and leaves locked layers alone.

## Good to know

- Lines on the layer you are filling still stop the fill, as they always did.
- Each click is one undo step.
- Fills on a pixel layer are pixels, so they stay as crisp as the rest of the art.

See [Fill](help:fill) for the vector bucket and [Pixel art](help:pixel-art) to start a pixel layer.