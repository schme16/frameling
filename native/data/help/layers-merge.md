Merging turns two or more layers into one, frame by frame, and it looks just as it did before.

- **Merge down:** puts the layer you're drawing on into the one below it. **Layers and artboards > Layer > Merge down**, **Ctrl+Alt+M**, or right-click the layer. The merged layer keeps the lower layer's name and place.
- **Merge picked layers:** pick several layers first (Ctrl or Shift and a click, see [Picking several layers](help:layers-pick-several)), then right-click one of them and choose **Merge**, or press **Ctrl+Alt+M**. The merged layer takes the top layer's name and sits where the bottom one was.

**What you get:**
- **Vector layers stay shapes.** Each frame's shapes are laid one layer over the next, so you can still pick and edit every one. A layer's see-through amount goes into its shapes.
- **Anything else becomes pixels.** If a pixel layer is in the mix, or a layer higher up has a [blend mode](help:blend-modes), [effects](help:effects), clipping, an offset or in-betweens, the merge is drawn as pixels exactly as you see it, so nothing changes look. Pixels come out at the finest pixel size of the pixel layers.
- **Frames line up.** Wherever any of the layers changes drawing, the merged layer gets a drawing of its own, so the animation plays the same.

**Good to know:**
- It's one step: **Undo** brings the layers back as they were.
- **Hidden layers** don't show, so a merge leaves them alone. Merge down into a hidden layer asks you to show it first.
- **Locked layers**, **masks**, **tile maps** and **camera layers** can't merge. Frameling tells you which one is in the way.
