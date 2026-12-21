**Turn into pixels** (also called **rasterize**) changes shapes into a grid of coloured squares, so you can paint on them like pixel art. Draw a character as shapes, then turn it into a sprite at the size your game wants.

**Do it:**
1. Pick a vector layer. Pick some shapes if you only want those, or pick none for the whole drawing.
2. Click **Turn into pixels** in **Properties**, or find it in the command palette, or in **Tools > Shapes and colour**.
3. Choose the settings, check **Now** and **After**, then click **Turn into pixels**.

## The settings

- **Where it goes:** **A new layer beside it** is the safe one, since your shapes are still there (they're hidden when all of them were turned). **In its place** takes the shapes out, and the pixels take over.
- **How many frames:** **This drawing**, **This clip** or **Every frame**. The number says how many drawings it reaches. Every frame can be slow, so it starts on one.
- **Edges:** **Hard** paints every pixel fully or leaves it empty, the pixel art look. **Soft** lets edge pixels be partly see-through, so curves look smooth. It starts on hard in a drawing that already has pixel layers, and soft in one that is all shapes.
- **Colour limit:** the most colours the pixels may have. Pick **2** to **64**, or type your own number. The best few are chosen from your drawing, and a limit higher than the colours you have changes nothing.
- **Colours (bit crushing):** the same thing as a slider. The right-hand end says **All** and then the number of colours the pixels really have, and changes nothing. Drag left and the colours are squeezed into the best few of them, so you get a retro, limited-palette look. Two colours gives a bold two-tone look. All the way left is **1 colour (black)**: a plain silhouette. Parts that are see-through stay see-through, and **After** shows the result as you drag. With **This clip** or **Every frame**, all the drawings share the same colours, so an animation does not shimmer.

## What you give up

Shapes can be reshaped and stay sharp at any size. Pixels can't: once they're pixels, zooming in shows the squares, and resizing blurs or blocks them. That's why you see the result first, and why one **Undo** puts it all back.

## Good to know

- Layer effects, opacity and blend mode move to the new layer, so it looks the same.
- A shape that moves between two keys is turned frame by frame.
- The pixels are the page's own: for a small sprite, make the page small first with **Scale everything** in [Page size](help:canvas-size).
- Want the chunky look without making the page small? Add the **Pixelate** [effect](help:effects) to the layer.
- Very large pages make a lot of pixels. The dialog tells you before you wait.

Going the other way? See [Turn pixels into shapes](help:convert-to-shapes). Want to keep shapes but make them plain? See [Brush tips](help:brush-tips).