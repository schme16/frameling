## Clip to the layer below

**Clip to the layer below** (a clipping mask) shows a layer only where the layer under it has drawing. Perfect for shading: colour the character on one layer, put a shading layer above it, clip it, and scribble shadows without going over the edge.

Pick the layer, then **Layers and artboards > Layer > Clip to the layer below** (Ctrl+Alt+G). A clipped layer shows a little bent arrow in the timeline.

## Masks

A **mask** is a layer that decides where the layer under it shows. You paint where it shows, instead of rubbing bits out, and you can change your mind any time.

- **Add one:** pick the layer, then press **Mask** in the Layers panel (or **Layers and artboards > Layer > Add a mask to this layer**, Ctrl+Alt+Shift+M). A purple mask layer appears above it, picked and ready. The first time, Frameling asks whether a new mask starts as **Paint where it shows** or **Paint where it hides**.
- **Paint on it** with any tool. What the mask hides shows faintly on the canvas, and what you've painted shows in purple. The eraser undoes a bit.
- **Switch between the mask and the layer:** Ctrl+Alt+J, or click the little mask mark on either row. The next stroke goes on the one you picked.
- **See which is which:** a mask row is purple and names the layers it masks, and those layers have a purple edge.
- **Turn it off for a moment:** click the mask switch on its row, where the eye would be. The mask and its drawing are kept.
- **Take it off for good:** **Take the mask off for good** in its menu. It becomes a plain layer that shows its drawing.
- **Flip it:** **Flip the mask** swaps shows-where-painted and hides-where-painted.

**Good to know:**

- A mask only reaches the layers under it in its own [folder](help:layer-folders), so it never cuts into the rest of your picture. Drag a mask out of its folder and Frameling asks once whether to keep it a mask or make it a plain layer.
- To mask with a layer you already drew, use **Layers and artboards > Layer > Use layer as a mask**.
- Masks work the same on vector and pixel layers, and every export agrees with the canvas. An off mask exports as off.
- Masks animate like any layer, and a [Soften effect](help:effects) on the mask gives soft edges.