Smooth lines and pixels can live side by side in one drawing. A layer can have another half of the other kind: the same frames, shown as one row, so "Ink" and "Ink (pixels)" stay together.

## Add the other half

Run **Add the other half (pixels or vectors) beside this layer** from the **Layers and artboards** menu. You are moved to the new half, and your tools draw that kind.

Press **Ctrl+Alt+X** to hop between the two halves.

A tool that only draws the other kind adds it for you. Pick **Shade** while you are on a vector layer called "Ink", draw, and the stroke lands on "Ink (pixels)" beside it. The first time, a note names the layer it made. After that it just happens.

## One row, two halves

The two layers show as **one row** in the Layers panel, so it does not fill up. The row has a Pixels chip and a Vectors chip, and the lit one is the half you are drawing on.

- **Click a chip** to go to that half.
- **Right-click a chip** to hide it, lock it, rename it, swap which half is on top, split it off, or delete just that half.
- The **eye** and **padlock** on the row do both halves at once.
- The **...** menu has everything for the pair, and each half too.

Drag the row and both halves move together. Duplicate it and you get a new pair.

## The frames stay together

Both halves always have keys in the same places, with the same holds. Add, move, stretch or delete a key on one and the other follows. A key you add by drawing on one half gets a blank key on the other. Copy and Paste carry both drawings, and moving a drawing (**Alt** with the arrow keys) moves both.

A glide (tween) stays with the half that has it.

## Undo

One **Undo** takes back the stroke and the layer it made, together. The document is exactly as it was.

## If you would rather not

- **Split the pair into two layers** makes them two ordinary layers again. Their frames and drawings stay, but they stop following each other. Press **Ctrl+K** and type it, or find it under **Pixels and vectors** in the **Layers and artboards** menu.
- In **Preferences, Behaviour**, answer **Just tell me how** to the question about drawing with no layer of that kind. Frameling then never makes a layer for you, and tells you how to add one.

**Good to know:**
- A locked half stops the other half's frames from changing. Unlock it first.
- Tile layers, the camera and a bones layer cannot have a pair.
- Files from before this open exactly as they were.

See also [Tools follow the layer](help:drawing-mode) and [Layers](help:timeline-layers).