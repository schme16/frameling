Turn on **Lock this layer to the palette** in the Palette panel (or **Tools > Palette > Lock this layer to the palette**).

From then on, every colour painted on that layer, by any tool, snaps to the **nearest palette colour**. The pencil, brush, shapes, bucket, dither and outline all follow it. Clearing with the eraser still clears.

**Reduce to palette** changes everything already on the frame to its nearest palette colour. Pixels that are more than half see-through become clear; the rest become solid.

**See-through palette colours.** If a palette colour has less than 100% opacity, pixels painted with it come out at exactly that opacity, and so does Reduce to palette. That means the Paint colour's own opacity has no say on a locked layer, so its picker shows no Opacity bar there and points you to the palette colour instead.

**How it works.** Pixels are stored as ordinary colours, not as numbers into the palette. When you change a palette colour, Frameling finds every pixel of the old colour and changes it (if you said yes to that). So if two palette colours are ever set to the same colour, their pixels can't be told apart afterwards. Undo is your friend.