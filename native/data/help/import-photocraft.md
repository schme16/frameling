A **Photocraft** file (.pcraft or .photocraft) is a layered picture. It comes in with every layer on its own, so you can paint over it, hide parts, or animate the layers.

**Bring one in:** choose **File > Import > Photocraft file...**, or open it with **File > Open**.

**What comes across:**
- Every picture layer, as a pixel layer, with its name, order, see-through, blend mode, whether it is showing, and its lock.
- Groups, as layer folders.
- Clipping (a layer that only shows where the one under it does).

**What can't, and is said:** layer masks, layer styles (shadows, glows, strokes), text, shape and adjustment layers (levels, curves and the like), blend modes Frameling doesn't have (they come in as normal), and anything that isn't RGB or grey at 8 bits. Each is named, with the layers it affected.

If no layer can be read but the file keeps a flattened preview, you get that on one layer, and it says so.

Good to know:
- The first time you add one to a drawing that already has something on it, Frameling asks whether to add it or open it as a new drawing, then remembers. Change it any time in **Preferences > Behaviour**.
- The file is treated with care: sizes are checked before anything is unpacked, and a file that points outside itself is refused. Nothing in it is ever run.
- A file that is damaged, or isn't what its name says, gives a plain message saying why and changes nothing.

For Photoshop and OpenRaster files, see [Opening a Photoshop, Krita or OpenRaster file](help:import-layered).