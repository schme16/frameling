Every [artboard](help:artboards) plays at its own speed, in frames per second (**fps**). A film shot can run at 24 while the game sprite beside it runs at 12, and neither is held twice or played too fast.

**Set one:** open the artboard, then type a number in the box at the right of the timeline's top bar, or in **Speed** under the Artboards panel's list. **Edit > Canvas size and speed...** does the same. It only changes the artboard you have open.

**A new artboard** starts at the speed of the one you're on, so a file where nothing differs stays tidy. Old files open with every artboard at the speed they always had.

**See them all:** once the speeds differ, each artboard in the panel says its own, like **12 fps**.

**Make them match:** press **Ctrl+K** and run **Give every artboard this speed**. Every artboard takes the speed of the one you're on. It's one undo.

**Playing and exporting:**
- **Play all in order** plays each artboard at its own speed.
- **Each as its own file**, and **Packed onto one sheet**, keep each artboard's speed. In the sheet's JSON every animation has its own fps.
- **All in order, as one** is one film, and a film has one speed. It uses the first artboard's, so the others run faster or slower, and the Export dialog tells you which. Export them as separate files to keep each speed.

**Good to know:**
- A [variation](help:variations) follows its original's speed until you change the speed inside the variation.
- With **frames on boards** (each board is one frame of one animation) every board plays at the document's speed, so there is no speed per artboard.

See [artboards as shots](help:artboards-shots) and [exporting artboards](help:artboards-export).