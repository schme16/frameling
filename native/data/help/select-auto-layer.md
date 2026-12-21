With the **Select** tool, a click picks whatever you can see under the pointer, on whichever layer it's on. The layer list moves to that layer for you, so you never have to hunt for the right layer first. It's on to begin with.

**Pick on several layers at once:** **Shift+click** adds a shape from another layer to what you've picked, and a box or lasso picks the shapes it covers on every layer. Then drag any of them, press the arrow keys, or press **Delete**, and they all go together. See [Moving picked layers together](help:layers-move-together).

**On pixel layers and tile maps too:** with the pixel **Select**, a click (not a drag) picks the pixels you can see there and moves the layer list to their layer, so you can drag them straight away. The first time, Frameling asks whether a click should pick **everything on that layer** or **just the piece you clicked** (the pixels touching it, corners included). A drag still draws a box as it always did. A click on a tile in a tile map goes to that tile map and picks the tile with its own **Select**.

**What counts as "what you can see":**
- The topmost thing at that spot wins, so where two things overlap you get the one in front. See-through pixels and empty tiles don't count, so a click goes on to what shows through them.
- **Hidden layers** are skipped, and so are layers in a hidden folder.
- **Locked layers** are skipped too, so you can pick what's under them. Frameling asks you the first time whether clicks should carry on through a locked layer or stop there and tell you which layer is locked. You can change your mind in **Preferences > Behaviour**.

**Turn it off:** in the **Select** tool's options, switch **Pick from any layer** off, or run **Select picks what you can see, on any layer** from the command palette (**Ctrl+K**). A click then only picks from the layer you're on.

**Good to know:**
- It looks at the frame you're on.
- A click on empty page lets go of what you picked, as it always did.
- With the [Transform handles](help:select-handles) on, you can click something on any layer and turn or stretch it straight away.

See [Select](help:tool-select) for picking in general.
