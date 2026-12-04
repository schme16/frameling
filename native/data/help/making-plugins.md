A plugin is a folder (or a **.zip** of it) with two files:

**manifest.json** says who it is and what it needs:

```
{
  "id": "flip-every-other-frame",
  "name": "Flip every other frame",
  "version": "1.0.0",
  "description": "Mirrors frames 2, 4, 6...",
  "author": "You",
  "main": "main.js",
  "permissions": ["document.read", "document.edit"]
}
```

The permissions are **document.read**, **document.edit**, **export**, **panels** and **network** (with a **network** list of https sites). Ask only for what you use; people see the list before they install.

Add `"apiVersion": 2` for the newer powers: **tools**, **canvas**, **shapes** and **files.read** (and **document.write**, another name for **document.edit**), the **events** list that says what the plugin wants to hear about, and **exporters**, which describes the options an export shows. People must switch on **tools**, **canvas**, **shapes** and **document.write** one by one, so ask for them only when you need them. Older plugins without `apiVersion` keep working exactly as before.

**main.js** is plain JavaScript. It runs in a worker, with no page and no files, and gets a **frameling** object:

- `frameling.commands.register({ id, label }, run)` adds a command to **Edit > Plugins**.
- `await frameling.document.get()` gives the drawing, `await frameling.document.state()` the frame and layer you're on.
- `await frameling.document.edit('Label', [ops])` changes it, as one Undo step. Ops include **flipDrawing**, **transformDrawing**, **setPixels**, **setLayer**, **setShapeStyle**, **addMarker** and **addClip** (which can also set how it plays: direction and repeat).
- `frameling.exporters.register({ id, label, extension }, (frames, info) => files)` adds an export. Frames are RGBA pictures. Hand back `[{ name, bytes }]`, `{ name, text }` or `{ name, image }` (Frameling makes the PNG).
- `frameling.panels.register({ id, title }, ui, onEvent)` adds a panel described as a tree of parts.
- `frameling.ui.notify('Done!')` shows a message.
- `frameling.progress(done, total)` says how far a long command or export has got. Frameling turns off a plugin that goes quiet for 60 seconds during a job (10 seconds otherwise), and every report that moves forward gives it a fresh 60 seconds. An export's reports also show in the Export dialog.
- Version 2: `frameling.events.on('frame.changed', fn)` hears about the document, selection and frame changing and exports starting and finishing. `frameling.tools.register(def, onPointer)` adds a tool (it answers with `{ overlay, ops }`). `frameling.canvas.overlay(list)` shows a guide. `frameling.shapes.register({ kind }, draw)` adds a kind of shape, with `shapes.place` and `shapes.update`. `frameling.files.pick()` reads one file the person picks. Frameling draws every picture the plugin sends; the plugin never gets a canvas.

While you work on it, **Preferences > Plugins > Install from folder...** installs straight from your folder; install again to update. The full guide, with every op and part, is **docs/plugins.md** in Frameling's source, and examples of each power are in **plugins/examples**.