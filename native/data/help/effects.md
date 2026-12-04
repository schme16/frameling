Effects change how a whole layer looks, without touching your drawing. Take them off any time.

## Add one

1. Pick the layer in the timeline.
2. Open the **Effects** panel (**View > Panels > Effects**, or the **Effects** menu).
3. Click an effect, then move the sliders until it looks right.

| Effect | Also called | What it does |
|---|---|---|
| **Soften** | Blur | Makes the layer soft and out of focus. |
| **Glow** | Outer glow | A soft light around the drawing. |
| **Shadow** | Drop shadow | A shadow behind the drawing, as if it floats. |
| **Colour adjust** | Hue / saturation / brightness / contrast | Shifts the colours, makes them stronger or greyer, lighter or darker. |
| **Outline** | Stroke | A solid line all the way round. Great for stickers and game sprites. |
| **Pixelate** | Mosaic | Big squares, like a censored photo or a retro game. |
| **Film grain** | Grain / noise | Fine speckle, like old film. |
| **Wave** | Ripple / heat shimmer | Bends the layer in waves. |
| **Colour fringe** | Chromatic aberration | Splits the red and blue apart, like a glitch. |
| **Dark corners** | Vignette | Darkens the edges so the eye settles in the middle. |
| **Motion blur** | Directional blur | Smears the layer in one direction, so a fast move looks fast. |
| **Paper tooth** | Dry brush texture | Catches on paper, like chalk. See [brush tips](help:brush-tips). |

The last five have their own page: [finishing touches](help:effects-finishing).

Sizes are in stage pixels, so a blur looks the same at any zoom.

To soften or glow just one shape instead of the whole layer, pick the shape first: see [effects on one shape](help:shape-effects).

## More than one

Effects run from the top of the list down: an outline then a glow puts the glow round the outline. Use **⋯ > Move up** or **Move down** to change the order.

- The **eye** turns an effect off for a moment. **⋯ > Remove** takes it away.
- **Reset to defaults** takes every effect off and sets the blend back to Normal.

## Animate an effect

Press the **key** button on an effect. Now moving a slider sets a **key** on this frame. Set another on a later frame and the setting changes smoothly in between: a glow can pulse, a blur can pull focus.

- A filled diamond means there is a key on this frame. **Remove key** takes it away.
- Press the key button again to stop animating.
- Colours don't animate; they keep one colour for the whole animation.

## Folders

For a layer in a [folder](help:layer-folders), pick **Folder** at the top of the panel to put the effect on the whole folder, like one shadow under a whole character.

## Good to know

- Every export (video, GIF, PNG, sprite sheets) shows effects exactly like the canvas. SVG and Lottie keep most of them too: the Export window says what each format keeps.
- Effects are remembered per drawing, so playback stays smooth.
- Inside a [symbol](help:symbols), effects, blend modes, masks and clipping work just like on the stage, and every copy of the symbol shows them. For one look on the whole symbol (one shadow under all of it), put the effect on the layer it sits on.