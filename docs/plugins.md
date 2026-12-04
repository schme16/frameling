# Plugins

A plugin adds commands, ways to export and panels to Frameling, and (version 2, with the person's yes) tools, its own
kinds of shape, guides on the canvas and options in the Export dialog. It is a folder (or a `.zip` of it) with a
`manifest.json` and one script. Examples are in `native/plugins/examples/`:

- `flip-every-other-frame` (version 1): a command and a panel that mirror every other key on the current layer (reads and
  edits the drawing).
- `contact-sheet` (version 1): two exports, a numbered contact sheet as a PNG and as a one-page PDF (export only).
- `star-kit` (version 2): its own kind of shape, a tool that stamps it and a panel that redraws it (`tools`, `shapes`).
- `drawing-guides` (version 2): a rule-of-thirds grid and a frame counter on the canvas, kept up to date by an event
  (`canvas`, `events`).
- `layer-fader` (version 2): a tool that answers with a preview and an edit (`tools`, `document.write`).
- `export-report` (version 2): an exporter with options (text, choice, number, switch) and export events.
- `runaway-test` (version 2): a deliberately badly behaved plugin (one command freezes, one grabs memory) for seeing the
  watchdog work. Not for everyday use.

**Version 1 plugins keep working unchanged.** A manifest without `apiVersion` (or with 1) is a version 1 plugin: same
API, same install question as before. Version 2 only adds.

Install one with **Plugins > Install a plugin...** (a `.zip`, or the same zip renamed `.flplugin`), or, while working on it, **Preferences > Plugins >
Install from folder...** (`install_from_folder` in `fl-app/src/app/plugins/mod.rs`). Installing again with the same `id` updates it.

## The manifest

```json
{
  "id": "flip-every-other-frame",
  "name": "Flip every other frame",
  "version": "1.0.0",
  "description": "Mirrors every other key on the layer you're on.",
  "author": "You",
  "main": "main.js",
  "permissions": ["document.read", "document.edit", "panels"],
  "network": [],
  "apiVersion": 1
}
```

A version 2 manifest adds `events` and `exporters` and may ask for more permissions:

```json
{
  "id": "star-kit",
  "name": "Star kit",
  "version": "1.0.0",
  "main": "main.js",
  "permissions": ["document.read", "tools", "shapes", "panels"],
  "events": ["frame.changed"],
  "exporters": { "report": { "options": [ { "id": "every", "type": "number", "label": "Every Nth frame", "min": 1, "max": 100, "default": 1 } ] } },
  "apiVersion": 2
}
```

| Field | |
|---|---|
| `id` | Lower case letters, numbers and dashes, 3 to 60 long. Stays the same across versions. |
| `name`, `version`, `description`, `author` | Shown in the install dialog and in Preferences > Plugins. |
| `main` | The script inside the package (default `main.js`). One file: bundle anything else into it. |
| `permissions` | What it needs. People see this list before installing. |
| `network` | With the `network` permission only: the https origins it talks to (`https://api.example.com`). |
| `apiVersion` | 1 (the default) or 2. A newer number than Frameling knows is refused with "needs a newer Frameling". Version 2 things in a version 1 manifest are refused, saying what to change. |
| `events` | Version 2. The events it wants to hear about (see Events). It hears nothing it did not list. |
| `exporters` | Version 2. `{ "<exporter id>": { "options": [...] } }`: what each exporter asks in the Export dialog (see Exporter options). |

| Permission | Lets it |
|---|---|
| (none) | Register commands and show short messages. |
| `document.read` | `frameling.document.get()` and `frameling.document.state()`. |
| `document.edit` | `frameling.document.edit()`. |
| `export` | `frameling.exporters.register()`. |
| `panels` | `frameling.panels.register()`. |
| `network` | `fetch`, `XMLHttpRequest` and `WebSocket` to the listed https sites, if the person allows it. |
| `tools` | Version 2. `frameling.tools.register()`: tools in the toolbox that hear the pointer. |
| `canvas` | Version 2. `frameling.canvas.overlay()`: a guide Frameling draws on top of the canvas. |
| `shapes` | Version 2. `frameling.shapes.*`: its own kinds of shape in the drawing. |
| `files.read` | Version 2. `frameling.files.pick()`: asks the person to pick a file, then reads that file only. |
| `app` | Version 2. `frameling.app.commands()`, `.run(id)` and `.set({...})`: presses Frameling's own commands and chooses what they act on. Needs a yes of its own, like `document.edit`. Never reaches files, accounts, other plugins or scripts (see [scripting.md](scripting.md)). |
| `document.write` | Version 2's spelling of `document.edit` (the same power; either works in a version 2 manifest). |

### How the person is asked

The install (and turn on, and update) dialog lists what the plugin asks for in plain words ("Draw on the canvas", "Add its
own tools", "Change your drawing", "Add its own kinds of shape"), with what each could do in the wrong hands and a
warning. In a **version 2** manifest the powers that change things (`document.write`, `tools`, `canvas`, `shapes`) and
`network` each have their own switch, **all off to start with**. The plugin installs either way and runs with the parts that
need a refused power left out: its `register` calls for them are ignored without an error, and `await frameling.permissions()`
says what it was given. A plugin that never asked for a power and uses it anyway gets an error and a message to the person.
A **version 1** manifest is asked as it always was (everything it lists is allowed, `network` has its own switch).

What was decided is remembered for each plugin: which powers were allowed, which were refused, the version it was decided
for. A newer version that asks for nothing it was not already asked about keeps the answer; one that asks for more stays
off until it is turned on and the person says yes (`same_permissions` in `fl-plugins/src/manifest.rs`). **Preferences >
Plugins** has a switch for each power: turning one off restarts the plugin without it at once; turning one on asks again.

**Who an update is trusted to be (the trust model).** An id is only a name: anyone can make a package with the same id. So the
decision is also tied to the plugin's code. When the person decides, Frameling saves a fingerprint (the SHA-256 of the script,
`code_fingerprint` in `fl-plugins/src/fingerprint.rs`) and where the package was picked from (the .zip's or folder's path). Installing the same id again:

- with the **same code** (same fingerprint): keeps what was allowed, wherever it came from;
- with **different code from the same place** (the same .zip path or folder, the usual "I rebuilt my plugin" case) and nothing
  new asked for: keeps what was allowed and records the new fingerprint;
- with **different code from another place, or from a place that is not known** (for example installed from a page that gave no
  path): asks again as an **Update**, with everything it asks for, and the old plugin stays as it was if the answer is no;
- that asks for **more** than it was asked about: asks again, as before.

A decision saved before fingerprints existed counts the stored copy's code as what was decided about. The fingerprint is
checked only when installing; the stored copy in the library is trusted as it always was (anyone who can change the app's
data folder can already do worse). Removing a plugin also forgets its saved decision and the export options it remembered.
Plugin ids may not be `constructor` or `prototype`, and what is saved is read into objects with no prototype, so an id or a
name from a plugin never finds something on `Object`.

## The API

The script runs in an embedded JavaScript engine (QuickJS, on a thread of its own) with a global `frameling` object. Everything that talks to Frameling returns a promise.

### Commands

```js
frameling.commands.register({ id: 'flip', label: 'Flip every other frame', description: '...' }, async () => { ... });
```

Shows in the **Plugins** menu and the command palette as `plugin.<plugin id>.<command id>`. People can give it a
shortcut in Preferences > Keyboard.

### The drawing

```js
const doc = await frameling.document.get();      // the whole document (see [format.md](format.md)), as saved
const st = await frameling.document.state();     // { frame, activeLayerId, selection, drawingId }
await frameling.document.edit('Label', [ops]);   // one undo step called "<plugin name>: Label"
const p = await frameling.document.selected();   // { frame, layerId, drawingId, shapes: [the shapes picked] } (document.read)
```

`console.log`, `info`, `warn` and `error` also go to whoever runs the code (a script's panel shows them; a plugin's are dropped
at the host). At most a hundred lines a second leave the plugin.

`get()` is a copy: changing it changes nothing. Pixel drawings hold `pixels` as a `Uint8ClampedArray` (RGBA) of just the painted part: `width` x `height` art pixels at (`x`, `y`) on the art grid (`x` and `y` are missing when 0).
Changes go through `edit()`, and only these ops exist (`fl-plugins/src/ops.rs`). A batch is all or nothing: one bad op
and nothing changes, and the promise rejects with a message saying why.

| Op | Fields |
|---|---|
| `flipDrawing` | `drawingId`, `axis: 'horizontal' \| 'vertical'` (vector: around the stage middle; pixel: the whole grid) |
| `transformDrawing` | `drawingId`, `matrix: [a, b, c, d, e, f]` (vector only) |
| `setPixels` | `drawingId`, `pixels` (width x height x 4 bytes, pixel only), and optionally `x`, `y`, `width`, `height` to put a different block (whole numbers, 0 to 16384; Frameling trims it to what is painted). Without them it replaces the block the drawing holds. |
| `setLayer` | `layerId`, any of `name`, `visible`, `locked`, `opacity` |
| `setDocument` | any of `name`, `fps` (1 to 120), `background` (`#rrggbb` or null) |
| `setShapeStyle` | `drawingId`, `shapeId`, any of `color`, `fill`, `opacity` |
| `removeShape` | `drawingId`, `shapeId` |
| `addMarker` / `removeMarker` | `frame`, `name` / `markerId` |
| `addClip` / `removeClip` | `name`, `start`, `end`, `loop`, `direction`, `repeat` / `clipId` |
| `addSwatch` | `name`, `color` |

`addClip`'s `direction` is `'forward'` (the default), `'reverse'`, `'pingpong'` or `'pingpong-reverse'`, and `repeat` is
how many times it plays, a whole number from 1 to 999. Give a `repeat` without `loop` and the clip plays that many times
instead of for ever; `loop: true` plays for ever and ignores `repeat`. Both are optional, so older plugins keep working
(`apiVersion` is still 1).

Edits are refused while a symbol or tile is open for editing in place.

### Exports

```js
frameling.exporters.register(
  { id: 'png', label: 'Contact sheet (PNG)', extension: 'png', multiple: false, transparent: false },
  async (frames, info) => [{ name: 'sheet.png', image: { width, height, data } }],
);
```

It shows in the **File** menu as **Export Contact sheet (PNG)...**. Frameling asks which frames and what size, asks
where to save, draws the frames exactly as the canvas does, and calls the function with:

- `frames`: `[{ width, height, data }]`, RGBA `Uint8ClampedArray`s, first to last. With `transparent: false` they're
  drawn on the stage colour (or white).
- `info`: `{ name, fps, width, height, scale, frameNumbers, clips, markers }`. Each clip is
  `{ name, start, end, loop, direction, repeat }`: `direction` is `'forward'`, `'reverse'`, `'pingpong'` (first to last
  and back, the end frames shown once) or `'pingpong-reverse'`, and `repeat` is how many times it plays when `loop` is
  false (1 = once; ignored when `loop` is true; for the back and forth directions each direction counts as one, so 1 is there only and 2 is there and back). `direction` and `repeat` came later and `apiVersion` is still 1, so
  older plugins that ignore them keep working. `frames` is always the chosen range in order: a plugin that wants a
  clip's play order builds it from these.

Return a list of files, each `{ name, bytes }` (a `Uint8Array`), `{ name, text }` (saved as UTF-8) or
`{ name, image: { width, height, data } }` (Frameling makes the PNG). With `multiple: true` they go into a folder the
person picks; otherwise the export must make exactly one file. Names are cut down to plain file names.
`OffscreenCanvas`, `createImageBitmap` and `CompressionStream` work in the worker (the contact sheet uses all three).

### Panels

```js
const panel = frameling.panels.register({ id: 'flip', title: 'Flip frames' }, ui, async (event) => { ... });
panel.update(nextUi);
```

A panel is described, not drawn. `ui` is a tree of these parts (`fl-plugins/src/ui_schema.rs`), at most 200 of them:

| Part | Fields | Event value |
|---|---|---|
| `column`, `row` | `children` | |
| `text` | `text`, `style: 'title' \| 'muted'` | |
| `divider` | | |
| `button` | `id`, `label`, `primary` | `true` |
| `checkbox` | `id`, `label`, `value` | boolean |
| `slider` | `id`, `label`, `min`, `max`, `step`, `value` | number |
| `number` | `id`, `label`, `value`, `min`, `max`, `step` | number |
| `text-input` | `id`, `label`, `value` | string (on Enter or leaving the box) |
| `select` | `id`, `label`, `options: [{ value, label }]`, `value` | string |
| `color` | `id`, `label`, `value` (`#rrggbb`) | string |

Events arrive as `{ id, value }`. Unknown parts are dropped. Text is shown as text, never as HTML.

### Messages

```js
frameling.ui.notify('Done!', 'success'); // 'info', 'success', 'warn' or 'error'
```

Shown as a toast starting with the plugin's name.

### Progress (long commands and exports)

```js
frameling.progress(done, total);   // e.g. frameling.progress(i + 1, frames.length)
```

Frameling turns a plugin off when it stays silent too long (see The watchdog): 10 seconds normally, 60 seconds while a command
or an export runs. A job that is long but moving should say so. Each report whose `done` is higher than the last one (and
`total` above 0) gives the job a fresh 60 seconds, and an exporter's reports also fill the progress bar in the Export dialog.
The call posts straight away, so it works from inside a long loop that never yields, and calls beyond ten a second are
dropped (the last one, `done === total`, always goes through). Reports that stand still or go backwards, are not numbers, or
come when no command or export is running count for nothing, so a loop that keeps calling `progress(1, 10)` is still stuck.
Only a real step buys more time: `done` must be at least half a percent of the job further than the last report that bought
time (at most 200 fresh starts for one job), and the job's size is the `total` of its first report, so tiny increases or a
`total` that keeps growing cannot hold the watchdog off. The progress bar still follows every forward report.

### Events (version 2)

```js
frameling.events.on('frame.changed', (e) => { ... });   // also 'document.changed', 'selection.changed', 'export.started', 'export.finished'
frameling.events.off('frame.changed', fn);
```

List the events in the manifest's `events`; asking to hear one that is not listed is an error. Payloads are summaries,
never the drawing:

| Event | Payload |
|---|---|
| `document.changed` | `{ label, frame, length, layers, drawings, shapes }`: counts, and the name of the last Undo step. Folded into one at most every 300 ms. |
| `selection.changed` | `{ count, ids }`: `ids` (up to 200) only with `document.read`. At most every 100 ms. |
| `frame.changed` | `{ frame }`. At most every 80 ms. |
| `export.started`, `export.finished` | `{ format, name }`, and for finished `{ ok, cancelled, error }`. `format` is the format id, or `plugin:<plugin>:<exporter>`. |

Changes the plugin makes itself are announced too, so a plugin that edits in answer to `document.changed` can keep itself busy: check what changed before editing. While a burst of changes goes by, only the newest is sent, once the gap is over. No more than 40 events a second go to a
plugin, and a plugin that does not finish handling them (200 waiting) stops being told, with a message.

### Exporter options (version 2)

Describe options in the manifest (or, for a plugin that works them out, as `options` in the `register` call; the manifest wins):

| Type | Fields |
|---|---|
| `number` | `id`, `label`, `min`, `max`, `step`, `default` |
| `choice` | `id`, `label`, `choices: [{ value, label }]`, `default` |
| `switch` | `id`, `label`, `default` |
| `text` | `id`, `label`, `maxLength`, `default` |

All take an optional `hint`. At most 20. They appear in the plugin's Export dialog; the values are checked against the
description (wrong kinds and out of range fall back to the default) and passed as the third argument:
`async (frames, info, options) => files`. Frameling remembers what was used for next time.

### Tools (version 2, `tools`)

```js
frameling.tools.register({ id: 'stamp', label: 'Star stamp', icon: 'polygon', layers: ['vector'], snap: true, keys: [{ id: 'bigger', label: 'Bigger stars' }] }, async (e) => {
  // e = { type: 'down' | 'move' | 'up' | 'hover' | 'cancel' | 'leave' | 'key', x, y, rawX, rawY, handle?, key?, pressure, shift, alt, mod, button, frame, drawingId, zoom }
  return { overlay: [...], ops: [...], label: 'Stamp', hint: 'Short message' };   // everything optional
});
```

The tool joins the toolbox (`group: extras`). It has no shortcut of its own, so a plugin can never take one of Frameling's keys; people can give it one in Preferences > Keyboard. `x` and `y` are in stage coordinates (document pixels). Frameling sends events
one at a time: while the plugin is still answering, pointer moves pile up into the newest one; presses and releases are never
dropped. The answer is checked: `overlay` is a draw list shown while the tool is picked, `ops` are the same edit ops as
`document.edit()` (applied as one undo step called `<plugin>: <label>`, and only if it was allowed `document.write`), and
`hint` is shown near the cursor. A tool that fails to answer within 2 seconds three times in a row is left alone.

**Handles.** A `handle` item in the tool's overlay (see Draw lists) is a dot the person can drag. Frameling hit-tests the
pointer against the handles of the tool's last overlay (as near as 8 screen pixels at any zoom). Over one, `hover` events
carry `handle: '<id>'`; pressing on one starts a drag, and the `down`, `move` and `up` of that drag all carry its `handle`
id, so the plugin moves whatever the handle stands for and answers with a new overlay. A press elsewhere has no `handle`. The mouse cursor is an open hand over a handle and a closed hand while it is dragged; the plugin does nothing for that.

**Snapping.** With `snap: true` in the tool's definition, `x` and `y` come pulled onto Frameling's snap lines the way the
built-in tools' points do (page, guides, grid, other shapes, the person's choices and distance from the Snap options;
Ctrl or Cmd, or snapping switched off, leaves the point alone), and Frameling shows the snap lines. `rawX` and `rawY` are
where the pointer really is, and are always sent. Without `snap`, `x` and `y` are raw, as before.

**Keys.** `keys: [{ id, label }]` (at most 8) names actions a tool listens for. Each becomes a command `plugin.<plugin id>.tool.<tool id>.key.<key id>`
("<Tool label>: <label>") in the command palette and Preferences > Keyboard, with **no key to start with**, so a plugin can
never take a key. It only runs while the tool is picked, and the plugin hears `{ type: 'key', key: '<id>', x, y, rawX, rawY }`
with the last pointer place. The commands go when the plugin is turned off.

### Canvas guides (version 2, `canvas`)

```js
frameling.canvas.overlay([{ type: 'line', x1: 0, y1: 0, x2: 100, y2: 100, stroke: '#ff0000' }]);   // [] takes it away
```

A guide drawn on top of the canvas in stage coordinates, never part of the drawing or an export, hidden while playing. At
most 30 updates a second.

The straight lines of a guide also count as snap lines: horizontal and vertical `line` items and `polygon` or `polyline`
sides, the edges and middle of each `rect`, and the sides and middle of each `ellipse` (at most 400 lines per guide). Frameling
snaps to them under **Plugin guides** in the Snap options (on for vector layers by default, off for pixel layers), with the
same distance, Ctrl and master switch as the other targets. They stop counting when the plugin is turned off or its
`canvas` power is switched off. The plugin does nothing to ask for this.

### Draw lists

Pictures a plugin sends (tool previews, guides, the drawing of a shape) are **draw lists**: plain data that Frameling checks
and draws itself. The plugin never gets a canvas. At most 1000 items and 20000 points; colours are `#rrggbb` or `#rrggbbaa`. At most 100 `text` items.

| Item | Fields |
|---|---|
| `line` | `x1`, `y1`, `x2`, `y2` |
| `rect` | `x`, `y`, `w`, `h`, `r` (corner radius) |
| `ellipse` | `cx`, `cy`, `rx`, `ry` |
| `polygon`, `polyline` | `points: [[x, y], ...]` |
| `path` | `d: [['M', x, y], ['L', x, y], ['Q', cx, cy, x, y], ['C', c1x, c1y, c2x, c2y, x, y], ['Z']]` |
| `text` | `x`, `y` (the left, middle or right of the first line's baseline, by `align`), `text`, `size`, `align`, `font`, `weight` (100 to 900), `italic` |
| `handle` | `id`, `x`, `y`, `size` (screen pixels, 4 to 40, default 10), `shape` (`square`, `circle` or `diamond`); in tool overlays only, at most 50 (see Tools) |

`font` is a family name: the fonts Frameling ships (Nunito, Inter) or one the text tools found on this computer (desktop). A
name that is not available, or is not a plain name (letters, numbers, spaces, dots and dashes), is drawn in plain sans-serif; a
plugin can never load a font from anywhere. In a shape's draw list a `text` item becomes an ordinary text shape in that font
(Nunito when it is not available), in the stage colour `fill`; a `handle` is left out.

Every item may have `stroke`, `fill`, `width`, `opacity`, `join`, `cap`; on guides also `dash: [on, off]` and `screen: true`
(widths and dashes in screen pixels, so they keep their size at any zoom). A line with no colour is a thin black line.
Every dash and gap is drawn at least half a screen pixel long (a pattern like `[1e-9, 1e-9]` is raised to that), and an outline that would be cut into more than 4000 dashes is drawn solid, so a dash pattern cannot stall the canvas.

### Shapes (version 2, `shapes`)

```js
frameling.shapes.register({ kind: 'star', label: 'Star', options: [/* the settings form, optional */] }, (props) => drawList);   // local coordinates, (0, 0) is the middle
const inst = await frameling.shapes.place('star', { points: 5 }, { x: 300, y: 200 }); // adds it, picks it; one undo step
await frameling.shapes.update(inst, 'star', { points: 7 });                            // redraws it, keeping what the person did to it
```

A plugin shape is **ordinary vector shapes**, so every tool, renderer and exporter (SVG, PDF, Lottie, ...) works on it, and
the file opens and looks right without the plugin. Frameling asks the plugin's draw function for a draw list, checks it,
turns it into path shapes tied together with a group id (`pg-<inst>`), and writes this into each part's `ext` bag under
`plugin.<plugin id>`: `{ kind, inst, part, props? }` (`props`, the settings, only on part 0; at most 64 KB of plain JSON, 12
deep). The file reader already keeps `ext` untouched. If the plugin draws nothing, a faint box with a cross stands in
(`placeholder: true`).

Moving, colouring or deleting the parts with the ordinary tools works. Changing the settings needs the plugin: when a
drawing that uses a plugin that is off or not installed opens, Frameling says so, with a **Turn it on** button
(`fl-app/src/app/plugins/shape_panel.rs`). A plugin can only redraw its own shapes (the ext key holds its id). At most 20 shapes a
second; a locked layer refuses them.

**Properties.** While a plugin with the `shapes` power is installed, Properties has a **Plugin shape** section
(`fl-app/src/app/plugins/shape_panel.rs`). With one plugin shape picked it says who made it, and:

- the plugin is on and gave `options` when it registered the kind (the same four kinds as exporter options: `number`,
  `choice`, `switch`, `text`): a **Change settings** form, drawn by Frameling. Choices and switches redraw the shape at
  once; numbers and text on Enter or when the box is left. Each is one undo step ("<plugin>: Redraw <kind>"). Values are
  checked against the options (`cleanValues`) and merged into the shape's `props`, so a plugin's own extra props survive.
- no `options` but the plugin has a panel: a **Change settings** button that opens that panel.
- the plugin is off: a **Turn it on** button (the usual question first if it asks for more than before).
- the plugin is not installed: a plain note; the shape is ordinary shapes.

**Redrawing keeps the person's work.** The first part's `ext` also holds `m` (where the plugin's coordinates sat on
the stage when it was last drawn) and `ref` (up to three anchor points as they were then). On a redraw Frameling finds
the move, scale, turn, flip or slant that took those points to where the parts' anchors are now (`refit` in
`fl-plugins/src/shapes.rs`) and puts the new drawing through the same change, so a star scaled 2x and turned stays scaled and turned
when its points change. The plugin's own origin `(0, 0)` stays where it was (it is no longer re-centred on the old
drawing's box). Shapes with no `m`/`ref` (placed by an earlier Frameling) and shapes whose points were edited one by one
(the anchor count changed) are redrawn centred on where the old drawing was, as before.

### Files (version 2, `files.read`)

```js
const f = await frameling.files.pick({ extensions: ['svg'], title: 'Pick a picture' });   // { name, bytes } or null
```

Shows the Open dialog. The person picks, the plugin gets that one file (up to 50 MB) and nothing else, and never a path.
Desktop only.

## How it runs

```
Frameling ──messages── plugin thread (QuickJS engine: prelude + plugin script)
```

1. `fl-plugins/src/engine.rs` starts one QuickJS runtime on a thread of its own for each running plugin, so a plugin stuck in a
   loop can never hold Frameling up. It has no files, no network (unless allowed, below) and no timers but the ones Frameling
   gives it. Its only way out is the two message channels in `Worker`.
2. The engine loads the prelude (`fl-plugins/src/prelude.js`), which builds `frameling` on top of the channels, then the plugin's script.
3. `fl-plugins/src/runtime.rs` answers on Frameling's side, every frame (`pump`). `fl-plugins/src/manager.rs` wires what the
   plugin registers into the app's command, panel and export registries, and takes it all away when the plugin is turned off.
   The windows are in `fl-app/src/app/plugins/`.

Turning a plugin off stops its engine, even if it's stuck in a loop (QuickJS's interrupt handler ends the loop).

### The watchdog

`fl-plugins/src/watchdog.rs`, started by each running plugin (`fl-plugins/src/runtime.rs`). It is a safety net for careless plugins (a loop that never ends,
a list that grows for ever), not a security boundary: a plugin set on mischief has other ways to be a nuisance and the
person can always turn it off.

- **Heartbeat.** Every second the host sends `{ t: 'ping' }` and the prelude answers `{ t: 'pong' }` from the plugin's
  own event loop, so a plugin stuck in a loop cannot answer. A ping unanswered for 10 seconds (60 seconds while a command or an
  export is running, which may think for a while) means stuck. A tick that comes very late (the computer slept) is not blamed on the plugin.
  `frameling.progress(done, total)` (see Progress) starts that count again while a command or export is running, when `done` has
  moved forward; the runtime hands it to the watchdog (`Watchdog.progress`) and, for an export, to the dialog's progress bar.
- **Measuring (off by default).** Preferences > Diagnostics has a switch, "Measure plugins' memory and speed"
  (`pluginDiagnostics`, off). Off: the heartbeat above still runs and nothing is counted. On, Preferences > Plugins shows a
  line per running plugin (`fl-plugins/src/diagnostics.rs`): the round trip of each ping (last, average and worst over a
  minute), and what the plugin asks of Frameling over the last minute (requests: calls, panel updates and canvas drawings, and
  the number of items in the drawings it sent).
- **Memory.** The engine counts what a plugin holds (`Worker::memory` in `fl-plugins/src/engine.rs`) and the watchdog looks every
  4 seconds; over 1 GB turns the plugin off (`WATCHDOG` in `fl-plugins/src/watchdog.rs`). The engine itself refuses more than
  1.25 GB (`MEMORY_CAP`), so the watchdog acts first. Each plugin has its own engine, so there is no separate process to measure.
- **Messages from the plugin are budgeted** (`admit` in `fl-plugins/src/runtime.rs`). Each second at most 600 requests (calls,
  registrations, panel updates, canvas drawings, subscriptions, progress) and about 24 MB of them (`approx_bytes`, a cheap
  estimate) are taken; the rest are dropped, a dropped call is answered with a refusal so the plugin's promise ends, and the
  person is told once. Answers to the host's own requests, heartbeats and error reports are never counted, so they cannot be starved.
- **What happens.** The plugin is turned off the ordinary way (so it stays off after a restart until the person turns it on),
  a plain toast says why with a **Turn it on** button, and Preferences > Plugins shows the same sentence.

`runaway-test` has a command for each case. The limits are in `WATCHDOG` (`fl-plugins/src/watchdog.rs`); the tests pass shorter ones.

## Threat model

**What we protect:** the person's files and computer, their other drawings, the app itself (its memory, its settings and its windows), and their trust that a plugin does what its install dialog said.

**Who we don't trust:** the plugin's code, completely. It may be careless or written to do harm. Everything it sends is
treated as hostile input.

**What the person decides:** whether to install it, after seeing what it asks for; whether to let it use the internet
(a separate switch, off by default); and when to turn it off or remove it.

### Boundaries

| Threat | What stops it |
|---|---|
| Reading files, running programs, Node | The plugin runs in a bare QuickJS engine (`fl-plugins/src/engine.rs`) with no files, no processes and no Node; it is not a browser or a page. Its only way out is the two message channels. |
| Reaching into the app's memory or settings | The engine has no DOM, storage or cookies, and no handle on the app at all: everything it asks for arrives as a message that `fl-plugins/src/runtime.rs` checks. `fl-plugins/tests/engine.rs` checks what the engine has. |
| Talking to the internet without asking | The engine has no network. The prelude removes `fetch`, `XMLHttpRequest`, `WebSocket`, `EventSource`, `WebTransport`, `indexedDB` and `caches` so the error is clear, and a plugin that was not allowed the internet has nothing to fetch with at all (`a_plugin_allowed_the_internet_reaches_only_its_listed_sites_and_one_that_was_not_cannot_fetch_at_all` in `fl-plugins/tests/engine.rs`). |
| Talking to sites it didn't list | `fetch` goes through Frameling's own client (`fl-plugins/src/net.rs`): the address must be https, its origin one of the listed ones, and every hop of a redirect is checked again. Plain `http:` is never allowed. At most a minute a request, 64 MB of answer and eight requests at a time. |
| Popups, navigation, forms, downloads | The engine has no windows, navigation, forms or downloads to ask for. |
| Changing the drawing in ways the app can't handle | Edits are a short list of ops, each checked (ids exist, numbers are finite and in range, arrays the right size). A batch is applied in one `store.update`, so it is one undo step, and a bad op leaves the drawing untouched. Without `document.edit` the call is refused. |
| Escaping through what Frameling draws | Panels are a small set of parts drawn by Frameling from checked data; text is text. Export file names are cut down to plain names, and the files are written by Frameling to the place the person picked. |
| Flooding the app | At most 50 commands, 10 exports, 5 panels, 200 panel parts nested at most 6 deep, 5000 ops a batch, and 1000 export files and 1 GB per export. Problems are shown at most three times. Exports can be cancelled; turning the plugin off kills it. |
| Doing more after an update | What was asked about is compared with the new manifest; anything new turns it off until approved again. A package with the same id but different code from somewhere else is asked about again too (see How the person is asked). |
| Elevated powers without a yes | Each of `document.write`, `tools`, `canvas`, `shapes` and `network` has its own switch, off to start with. The host checks the grant on every message (`can` needs it both listed in the manifest and granted), so a plugin cannot use a power it was refused or never asked for. |
| Drawing on the canvas or over Frameling's own screen | Plugins never get a canvas. Tools, guides and shapes send **draw lists**: plain data, checked (known items, finite numbers, hex colours only, at most 1000 items and 20000 points) and drawn by Frameling, inside the canvas, never in the page. Text is drawn with a fixed font. |
| A tool or shape that hangs | Tool answers must come within 2 s (three misses in a row and it is left alone); a shape's draw function within 5 s. Pointer moves are folded while it is busy, so nothing queues up; a press, release or cancel is never dropped. |
| A tool or shape flooding the drawing | Tool ops are the same checked ops (at most 5000 a batch, one undo step); at most 20 shapes a second; each shape's settings at most 64 KB. Events: at most 40 a second, and a plugin that does not finish them stops getting them. |
| Reading files | `files.read` shows the system's Open dialog; the plugin gets one file the person picked, never a path. |
| Reading the drawing through events | Events are counts and a label. Selection ids need `document.read`. |
| A plugin pretending to be part of Frameling | Its commands sit in Edit > Plugins and its toasts start with its name. Its panels have a puzzle-piece icon. |

### What is not covered

- **A guide on the canvas can mislead.** A plugin allowed to draw on the canvas can cover or imitate things inside the
  canvas area (it cannot reach outside it). The dialog says so; Preferences > Plugins can turn it off at once.
- **A plugin you allowed to edit can still spoil your drawing.** Undo takes it back, but a plugin that makes a lot of
  changes over time can make that tedious. Save before trying a new plugin.
- **A plugin can use CPU and memory** in its worker (the watchdog turns it off over 1 GB). It can't freeze the app (it runs on another thread), and turning
  it off stops it.
- **Data you let it see can be shown back to you** in its panel or messages. Without the network permission it has no
  way to send it anywhere.
- **A plugin with the network permission can send what it reads to the sites it listed.** That's why the switch is
  separate and off by default, and why sites must be listed.
- **There's no code signing or plugin store.** People install files they got from somewhere; the dialog shows the
  author's name as the plugin claims it. A future gallery would need signing and review.
- **Side channels** (timing, Spectre-style attacks against the process Frameling runs in) are outside this design. The engine
  shares Frameling's process; we don't rely on anything beyond what it is given.

## Where plugins are kept

In Frameling's settings folder, under `plugins/`: one `<id>.zip` for each plugin (Preferences > Plugins > Show plugins folder),
and `plugins.json` beside them with what was decided (`fl-plugins/src/manager.rs`): whether it is on, which powers were allowed,
which it was asked about, the version it was decided for, the code fingerprint and the source path it came from. Export
options are remembered in `plugins/export-options.json` (forgotten when the plugin is removed). `frameling.apiVersion` is 2 in
the sandbox; a plugin that must run on an older Frameling checks it.

## Tests

- `fl-plugins/tests/engine.rs`: the engine and the watchdog (a loop that never ends, a busy job that reports progress, too
  much memory, timers, mistakes reported with their line, the network rule), the example plugins loading and registering
  what they say, and Scripts runs.
- `fl-plugins/tests/goldens.rs`: the manifests, rules, draw lists, options, events and diagnostics held to what the TypeScript
  app answered (`native/goldens/plugins`). `fl-plugins/tests/shapes.rs`: draw lists becoming ordinary shapes, the anchors a
  shape remembers, a shape drawn again after the person moved it. `fl-plugins/tests/smoke.rs`: a command running end to end.
- The windows (the install question, the Plugins page, panels, tools and the shape section) are in `fl-app/src/app/plugins/`;
  `FRAMELING_PLUGIN_DEMO` (see `fl-app/src/app/plugins/mod.rs`) steps the real app through an install, a panel and a command
  for pictures, under xvfb. The old Electron end to end check (`scripts/e2e/plugins.cjs`) is in git history at `36ea6fc3`
  (no native equivalent yet for the version 2 flow in a real window).
