In **Frames on boards** every frame is a board, and all the boards use **one set of layers**. Add a layer called Lines once and every frame has a Lines layer. Each frame keeps its own pixels on it, so frame 7's lines are not frame 8's. This is how Aseprite works: layers go one way, frames the other.

**Add, rename, hide, lock, reorder:** do it on any frame, in the [Layers](help:timeline-layers) panel or on the timeline. Every frame follows, because there is only one stack. The note at the top of the Layers panel says **on every frame** so you know.

**Delete a layer:** it goes from every frame, with what was drawn on it. **Duplicate** copies it on every frame too, with its own copies of the pictures. Both are one undo step.

**New boards:** a new board starts with the same layers and nothing drawn on them.

## A file that already has layers per board

Frameling never rewrites a file on its own. When you open frames on boards where each board has its own layers, Frameling asks once whether to put them on one stack, and remembers your answer (change it any time in Preferences > Behaviour). To do it later, run **Layers and artboards > Put the frames on one stack of layers**.

Layers with the same kind and name join up, so 23 frames that each have Lines end up with one Lines. A layer only some frames have is added to the stack, and the others are empty there. If two boards disagree about a setting, the open board's wins. One undo step puts it back, and **Give each board its own layers** does the same on purpose.

## Good to know

- **Sprites on a sheet** keep a stack per board, because each board is a different sprite.
- **Variations** (linked copies) need layers of their own, so making one is off while the frames share a stack. Give each board its own layers first.
- Going from boards to timeline frames matches layers by their place in the one stack, so nothing is merged by name.

See also [The four ways to build a sprite](help:pixel-ways) and [Artboards](help:artboards).