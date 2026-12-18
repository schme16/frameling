With the **Select** tool, a click picks whatever you can see under the pointer, on whichever layer it's on. The layer list moves to that layer for you, so you never have to hunt for the right layer first. It's on to begin with.

**Try it:** draw on two layers, then click each shape in turn. The picked layer lights up in the layer list as you go.

**What counts as "what you can see":**
- The topmost thing at that spot wins, so where two shapes overlap you get the one in front.
- **Hidden layers** are skipped, and so are layers in a hidden folder.
- **Locked layers** are skipped too, so you can pick what's under them. Frameling asks you the first time whether clicks should carry on through a locked layer or stop there and tell you which layer is locked. You can change your mind in **Preferences > Behaviour**.

**Turn it off:** in the **Select** tool's options, switch **Pick from any layer** off, or run **Select picks what you can see, on any layer** from the command palette (**Ctrl+K**). A click then only picks from the layer you're on.

**Good to know:**
- It looks at the frame you're on.
- A click on empty page lets go of what you picked, as it always did.
- A pick is on one layer at a time, so clicking something on another layer starts a new pick there, even with **Shift** held.
- With the [Transform handles](help:select-handles) on, you can click something on any layer and turn or stretch it straight away.

See [Select](help:tool-select) for picking in general.
